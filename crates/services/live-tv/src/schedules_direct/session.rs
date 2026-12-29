//! The Schedules Direct session: the login and the token it keeps, the calls that carry it, and the account's lineup and headends.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use laravel::container::{Inject, singleton};
use laravel::http::client::{self, PendingRequest};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, from_value};

use super::replies::{Headend, Lineup, Map, Token};
use larafin_db::GuideChannel;

pub(super) const API: &str = "https://json.schedulesdirect.org/20141201";

/// Codes a fresh login fixes: missing, invalid or expired token.
const TOKEN_CODES: [i64; 3] = [1004, 1010, 4006];

/// Codes saying the service itself is down.
const OFFLINE_CODE: i64 = 3000;

/// A failed login waits this long before the next one, as Jellyfin's first LoginBackoffMinutes.
const LOGIN_BACKOFF_SECONDS: i64 = 1800;

const OFFLINE_BACKOFF_SECONDS: i64 = 3600;

/// Per account, what the process keeps between refreshes: the token, the login's wait, and the day the image limit was hit.
#[derive(Default)]
pub(super) struct Memory {
    token: Option<String>,
    login_retry: Option<i64>,
    pub(super) image_limit: Option<String>,
    offline_until: Option<i64>,
    pub(super) rejected: HashSet<String>,
    pub(super) images: HashMap<String, String>,
}

/// Every account's [`Memory`] of this application. A service, not a static: a session reaches it through the container,
/// and each application keeps its own.
#[derive(Default)]
pub(super) struct Memories {
    pub(super) accounts: Mutex<HashMap<String, Memory>>,
}

#[singleton]
async fn memories() -> laravel::Result<Memories> {
    Ok(Memories::default())
}

impl Memories {
    /// Whether the service reported itself offline within the hour: no request is sent until then.
    fn offline(&self, username: &str) -> bool {
        self.accounts.lock().unwrap().get(username).and_then(|m| m.offline_until).is_some_and(|until| until > laravel::now().timestamp().as_second())
    }

    fn set_offline(&self, username: &str) {
        self.accounts.lock().unwrap().entry(username.to_owned()).or_default().offline_until = Some(laravel::now().timestamp().as_second() + OFFLINE_BACKOFF_SECONDS);
    }
}

/// The account a provider names: the SchedulesDirect username, its password in clear and the lineup it watches.
pub struct Account<'a> {
    pub username: &'a str,
    pub password: &'a str,
    pub lineup: &'a str,
}

/// A login for one refresh (or one save): the token every call of it carries.
pub struct Session<'a> {
    pub(super) account: Account<'a>,
    pub(super) token: String,
    pub(super) memories: Inject<Memories>,
}

#[derive(Serialize)]
struct Login<'a> {
    username: &'a str,
    password: String,
}

pub(super) fn code(value: &Value) -> i64 {
    value.get("code").and_then(Value::as_i64).unwrap_or(0)
}

/// A reply's JSON; a failed status without an SD code is an error, one with a code is left to `parse` and the token check.
async fn reply(request: PendingRequest) -> laravel::Result<Value> {
    let response = request.await.map_err(|_| laravel::abort(500))?;
    let successful = response.successful();
    let value = response.json::<Value>().map_err(|_| laravel::abort(500))?;
    if !successful && code(&value) == 0 {
        return Err(laravel::abort(500));
    }
    Ok(value)
}

/// A reply read as `T`; an SD error code in it is an error.
pub(super) fn parse<T: DeserializeOwned>(value: Value) -> laravel::Result<T> {
    match code(&value) {
        0 => from_value(value).map_err(|_| laravel::abort(500)),
        _ => Err(laravel::abort(500)),
    }
}

/// SchedulesDirect's countries, as it answers them: the service asks for no account.
pub async fn countries() -> laravel::Result<Value> {
    reply(client::get(format!("{API}/available/countries"))).await
}

/// Logs in with the account, or refuses while a failed login is waiting out its backoff; the token is kept for the next refresh.
async fn login(memories: &Memories, account: &Account<'_>) -> laravel::Result<String> {
    let now = laravel::now().timestamp().as_second();
    if memories.accounts.lock().unwrap().get(account.username).and_then(|m| m.login_retry).is_some_and(|retry| now < retry) {
        return Err(laravel::abort(500));
    }
    let result = login_call(account).await;
    let mut memory = memories.accounts.lock().unwrap();
    let entry = memory.entry(account.username.to_owned()).or_default();
    match result {
        Ok(token) => {
            entry.token = Some(token.clone());
            entry.login_retry = None;
            Ok(token)
        }
        Err(error) => {
            entry.login_retry = Some(now + LOGIN_BACKOFF_SECONDS);
            Err(error)
        }
    }
}

/// The password as SchedulesDirect takes it: the SHA-1 of it, in hex.
pub fn password_hash(password: &str) -> String {
    hex::encode(digest(&SHA1_FOR_LEGACY_USE_ONLY, password.as_bytes()))
}

/// The token of the account, the password in `/token`'s form, and the token it answers with.
async fn login_call(account: &Account<'_>) -> laravel::Result<String> {
    let body = Login { username: account.username, password: password_hash(account.password) };
    let token: Token = from_value(reply(client::post(format!("{API}/token")).json(body)).await?).map_err(|_| laravel::abort(401))?;
    match (token.message.as_deref(), token.token) {
        (Some("OK"), Some(token)) => Ok(token),
        _ => Err(laravel::abort(401)),
    }
}

/// As Jellyfin's `Validate`: the login when asked, the service's status, and the lineup added to the account when asked and missing.
pub async fn validate(account: Account<'_>, login: bool, listings: bool) -> laravel::Result<()> {
    if login && (account.username.is_empty() || account.password.is_empty()) {
        return Err(laravel::abort(400));
    }
    let mut session = Session::open(account).await?;
    session.check_online().await?;
    if listings {
        if session.account.lineup.is_empty() {
            return Err(laravel::abort(400));
        }
        if !session.has_lineup().await? {
            session.add_lineup().await?;
        }
    }
    Ok(())
}

impl<'a> Session<'a> {
    pub async fn open(account: Account<'a>) -> laravel::Result<Self> {
        let memories = laravel::resolve::<Memories>().await?;
        if memories.offline(account.username) {
            return Err(laravel::abort(500));
        }
        let cached = memories.accounts.lock().unwrap().get(account.username).and_then(|m| m.token.clone());
        let token = match cached {
            Some(token) => token,
            None => login(&memories, &account).await?,
        };
        Ok(Self { account, token, memories })
    }

    /// Sends a call with the token; a token code logs in again and sends the call once more.
    pub(super) async fn call(&mut self, build: impl Fn(&str) -> PendingRequest) -> laravel::Result<Value> {
        let value = reply(build(&self.token.clone())).await?;
        if code(&value) == OFFLINE_CODE {
            self.memories.set_offline(self.account.username);
            return Err(laravel::abort(500));
        }
        if !TOKEN_CODES.contains(&code(&value)) {
            return Ok(value);
        }
        self.token = login(&self.memories, &self.account).await?;
        reply(build(&self.token.clone())).await
    }

    /// The service's status: Offline is an error, as Jellyfin's refresh stops on it.
    pub async fn check_online(&mut self) -> laravel::Result<()> {
        let value = self.call(|t| client::get(format!("{API}/status")).header("token", t)).await?;
        if value.pointer("/systemStatus").and_then(Value::as_array).into_iter().flatten().any(|s| s["status"] == "Offline") {
            self.memories.set_offline(self.account.username);
            return Err(laravel::abort(500));
        }
        Ok(())
    }

    /// The lineup's stations as guide channels, in the lineup's order: a station's name, or else its channel number.
    pub async fn stations(&mut self) -> laravel::Result<Vec<GuideChannel>> {
        let lineup = self.account.lineup.to_owned();
        let root: Lineup = parse(self.call(|t| client::get(format!("{API}/lineups/{lineup}")).header("token", t)).await?)?;
        Ok(root
            .map
            .iter()
            .map(|m| {
                let station = root.stations.iter().find(|s| s.station_id.eq_ignore_ascii_case(&m.station_id));
                let number = channel_number(m);
                let name = station.and_then(|s| s.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or(number);
                GuideChannel { id: station.map_or_else(|| m.station_id.clone(), |s| s.station_id.clone()), name }
            })
            .collect())
    }

    /// Whether the account has the lineup, as Jellyfin's `HasLineup`: a 400 means it has none.
    pub async fn has_lineup(&mut self) -> laravel::Result<bool> {
        let value = self.call(|t| client::get(format!("{API}/lineups")).header("token", t)).await?;
        let lineups = value.get("lineups").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(lineups.iter().any(|l| l["lineup"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(self.account.lineup))))
    }

    /// Adds the lineup to the account (`PUT /lineups/{id}`): a refusal is an error, as Jellyfin's `AddLineupToAccount`.
    pub async fn add_lineup(&mut self) -> laravel::Result<()> {
        let lineup = self.account.lineup.to_owned();
        let value = self.call(|t| client::put(format!("{API}/lineups/{lineup}")).header("token", t)).await?;
        if code(&value) != 0 {
            return Err(laravel::abort(500));
        }
        Ok(())
    }

    /// The lineups of a headend in a country and postal code, as Jellyfin's `GetHeadends`: name, then lineup id.
    pub async fn headends(&mut self, country: &str, postal: &str) -> laravel::Result<Vec<(String, String)>> {
        let value = self.call(|t| client::get(format!("{API}/headends")).query([("country", country), ("postalcode", postal)]).header("token", t)).await?;
        let headends: Vec<Headend> = parse(value)?;
        Ok(headends
            .into_iter()
            .flat_map(|h| h.lineups)
            .map(|l| {
                let id = l.lineup.clone().filter(|s| !s.trim().is_empty()).or_else(|| l.uri.as_deref().and_then(|u| u.rsplit('/').next().map(str::to_owned))).unwrap_or_default();
                (l.name.filter(|n| !n.trim().is_empty()).or(l.lineup).unwrap_or_default(), id)
            })
            .collect())
    }
}

/// The channel number a map entry shows: its logical number, else its channel, else its ATSC pair; leading zeros go.
fn channel_number(map: &Map) -> String {
    let number = map.logical_channel_number.clone().filter(|n| !n.trim().is_empty()).or_else(|| map.channel.clone().filter(|n| !n.trim().is_empty()));
    number.unwrap_or_else(|| format!("{}.{}", map.atsc_major, map.atsc_minor)).trim_start_matches('0').to_owned()
}
