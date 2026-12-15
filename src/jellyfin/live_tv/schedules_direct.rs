//! Schedules Direct, as Jellyfin's SchedulesDirect provider: a token from the account, the lineup's stations as guide channels,
//! and each mapped station's programmes for the guide window: one schedule request per station for all its days, then the
//! programme details in batches of 5000 ids.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use laravel::http::client::{self, PendingRequest};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use laravel::time::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value};

use super::xmltv::{GuideProgram, Kinds};
use crate::jellyfin::api::live_tv::logo_tag;
use crate::models::GuideChannel;

const API: &str = "https://json.schedulesdirect.org/20141201";
/// The most programme ids one `/programs` request takes.
const MAX_PROGRAMS_PER_REQUEST: usize = 5000;
/// Jellyfin's guide window: now and the 7 default guide days.
const GUIDE_DAYS: i64 = 7;
/// Codes a fresh login fixes: missing, invalid or expired token.
const TOKEN_CODES: [i64; 3] = [1004, 1010, 4006];
/// Codes saying a station or a day will never have a schedule, so it is skipped rather than failing the station.
const NEVER_CODES: [i64; 4] = [7020, 7030, 2200, 2201];
/// Codes saying the service itself is down.
const OFFLINE_CODE: i64 = 3000;
/// Codes saying the account's image downloads are used up for the day.
const IMAGE_LIMIT_CODES: [i64; 2] = [5002, 5003];
/// The artwork index takes 500 programme ids a request; only programmes ending within the cache window get images.
const MAX_IMAGE_PROGRAMS_PER_REQUEST: usize = 500;
const IMAGE_CACHE_DAYS: i64 = 2;
/// A failed login waits this long before the next one, as Jellyfin's first LoginBackoffMinutes.
const LOGIN_BACKOFF_SECONDS: i64 = 1800;
const OFFLINE_BACKOFF_SECONDS: i64 = 3600;
const IMAGE_NOT_FOUND: i64 = 5000;
const MAX_REJECTED_IMAGES: usize = 10_000;

/// Per account, what the process keeps between refreshes: the token, the login's wait, and the day the image limit was hit.
#[derive(Default)]
struct Memory {
    token: Option<String>,
    login_retry: Option<i64>,
    image_limit: Option<String>,
    offline_until: Option<i64>,
    rejected: HashSet<String>,
    images: HashMap<String, String>,
}

static MEMORY: LazyLock<Mutex<HashMap<String, Memory>>> = LazyLock::new(Default::default);

/// Whether the service reported itself offline within the hour: no request is sent until then.
fn offline(username: &str) -> bool {
    MEMORY.lock().unwrap().get(username).and_then(|m| m.offline_until).is_some_and(|until| until > laravel::now().timestamp().as_second())
}

fn set_offline(username: &str) {
    MEMORY.lock().unwrap().entry(username.to_owned()).or_default().offline_until = Some(laravel::now().timestamp().as_second() + OFFLINE_BACKOFF_SECONDS);
}

/// The account a provider names: the SchedulesDirect username, its password in clear and the lineup it watches.
pub struct Account<'a> {
    pub username: &'a str,
    pub password: &'a str,
    pub lineup: &'a str,
}

/// A login for one refresh (or one save): the token every call of it carries.
pub struct Session<'a> {
    account: Account<'a>,
    token: String,
}

#[derive(Serialize)]
struct Login<'a> {
    username: &'a str,
    password: String,
}

#[derive(Deserialize)]
struct Token {
    message: Option<String>,
    token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lineup {
    #[serde(default)]
    map: Vec<Map>,
    #[serde(default)]
    stations: Vec<Station>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Map {
    #[serde(rename = "stationID")]
    station_id: String,
    channel: Option<String>,
    logical_channel_number: Option<String>,
    #[serde(default)]
    atsc_major: i64,
    #[serde(default)]
    atsc_minor: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Station {
    #[serde(rename = "stationID")]
    station_id: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Headend {
    #[serde(default)]
    lineups: Vec<LineupInfo>,
}

#[derive(Deserialize)]
struct LineupInfo {
    lineup: Option<String>,
    name: Option<String>,
    uri: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleRequest<'a> {
    #[serde(rename = "stationID")]
    station_id: &'a str,
    date: &'a [String],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    code: Option<i64>,
    #[serde(default)]
    programs: Vec<ScheduledProgram>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduledProgram {
    #[serde(rename = "programID")]
    program_id: Option<String>,
    air_date_time: Option<String>,
    #[serde(default)]
    duration: i64,
    new: Option<bool>,
    live_tape_delay: Option<String>,
    #[serde(default)]
    premiere: bool,
    is_premiere_or_finale: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShowImages {
    #[serde(rename = "programID")]
    program_id: Option<String>,
    code: Option<i64>,
    #[serde(default)]
    data: Vec<Image>,
}

#[derive(Deserialize)]
struct Image {
    uri: Option<String>,
    width: Option<String>,
    height: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    #[serde(rename = "programID")]
    program_id: String,
    code: Option<i64>,
    #[serde(default)]
    has_image_artwork: bool,
    #[serde(default)]
    titles: Vec<Title>,
    episode_title150: Option<String>,
    descriptions: Option<Descriptions>,
    original_air_date: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    metadata: Vec<Metadata>,
    #[serde(default)]
    content_rating: Vec<ContentRating>,
    entity_type: Option<String>,
    audience: Option<String>,
    movie: Option<Movie>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Title {
    title120: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptions {
    #[serde(default)]
    description100: Vec<Text>,
    #[serde(default)]
    description1000: Vec<Text>,
}

#[derive(Deserialize)]
struct Text {
    description: Option<String>,
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(rename = "Gracenote")]
    gracenote: Option<Gracenote>,
}

#[derive(Deserialize)]
struct Gracenote {
    season: Option<i32>,
    episode: Option<i32>,
}

#[derive(Deserialize)]
struct ContentRating {
    code: Option<String>,
}

#[derive(Deserialize)]
struct Movie {
    year: Option<String>,
}

fn code(value: &Value) -> i64 {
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
fn parse<T: DeserializeOwned>(value: Value) -> laravel::Result<T> {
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
async fn login(account: &Account<'_>) -> laravel::Result<String> {
    let now = laravel::now().timestamp().as_second();
    if MEMORY.lock().unwrap().get(account.username).and_then(|m| m.login_retry).is_some_and(|retry| now < retry) {
        return Err(laravel::abort(500));
    }
    let result = login_call(account).await;
    let mut memory = MEMORY.lock().unwrap();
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
        if offline(account.username) {
            return Err(laravel::abort(500));
        }
        let cached = MEMORY.lock().unwrap().get(account.username).and_then(|m| m.token.clone());
        let token = match cached {
            Some(token) => token,
            None => login(&account).await?,
        };
        Ok(Self { account, token })
    }

    /// Sends a call with the token; a token code logs in again and sends the call once more.
    async fn call(&mut self, build: impl Fn(&str) -> PendingRequest) -> laravel::Result<Value> {
        let value = reply(build(&self.token.clone())).await?;
        if code(&value) == OFFLINE_CODE {
            set_offline(self.account.username);
            return Err(laravel::abort(500));
        }
        if !TOKEN_CODES.contains(&code(&value)) {
            return Ok(value);
        }
        self.token = login(&self.account).await?;
        reply(build(&self.token.clone())).await
    }

    /// The service's status: Offline is an error, as Jellyfin's refresh stops on it.
    pub async fn check_online(&mut self) -> laravel::Result<()> {
        let value = self.call(|t| client::get(format!("{API}/status")).header("token", t)).await?;
        if value.pointer("/systemStatus").and_then(Value::as_array).into_iter().flatten().any(|s| s["status"] == "Offline") {
            set_offline(self.account.username);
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

    /// The programmes of each station for the guide window; a station that cannot be read is skipped, so its old programmes stay.
    pub async fn programs(&mut self, stations: &[String]) -> Vec<GuideProgram> {
        let dates = guide_dates();
        let mut programs = Vec::new();
        for station in stations {
            match self.station_programs(station, &dates).await {
                Ok(found) => programs.extend(found),
                Err(error) => tracing::warn!(?error, station, "Schedules Direct station skipped"),
            }
        }
        programs
    }

    async fn station_programs(&mut self, station: &str, dates: &[String]) -> laravel::Result<Vec<GuideProgram>> {
        let body = [ScheduleRequest { station_id: station, date: dates }];
        let value = self.call(|t| client::post(format!("{API}/schedules")).json(&body).header("token", t)).await?;
        let days: Vec<Day> = match value {
            Value::Array(_) => parse(value)?,
            _ => vec![parse(value)?],
        };
        let mut scheduled = Vec::new();
        for day in days {
            match day.code.unwrap_or(0) {
                0 => scheduled.extend(day.programs),
                code if NEVER_CODES.contains(&code) => {}
                _ => return Err(laravel::abort(500)),
            }
        }
        let mut ids: Vec<String> = scheduled.iter().filter_map(|p| p.program_id.clone()).filter(|id| !id.is_empty()).collect();
        ids.sort();
        ids.dedup();
        let mut details = Vec::with_capacity(ids.len());
        for batch in ids.chunks(MAX_PROGRAMS_PER_REQUEST) {
            let value = self.call(|t| client::post(format!("{API}/programs")).json(batch).header("token", t)).await?;
            let found: Vec<Details> = parse(value)?;
            details.extend(found.into_iter().filter(|d| d.code.unwrap_or(0) == 0));
        }
        let by_id: HashMap<&str, &Details> = details.iter().map(|d| (d.program_id.as_str(), d)).collect();
        // Artwork uris are ephemeral, so the index is asked for fresh, and only for the programmes that get cached.
        let mut image_ids: Vec<String> = scheduled.iter().filter(|a| will_be_cached(a)).filter_map(|a| a.program_id.clone()).filter(|id| by_id.get(id.as_str()).is_some_and(|d| d.has_image_artwork)).collect();
        image_ids.sort();
        image_ids.dedup();
        let images = self.images(&image_ids, &dates[0]).await;
        let mut programs = Vec::with_capacity(scheduled.len());
        for airing in &scheduled {
            let Some(id) = airing.program_id.as_deref().filter(|id| !id.is_empty()) else { continue };
            // A programme without details (queued, or refused) fails the station, which keeps its previous programmes.
            let Some(detail) = by_id.get(id) else { return Err(laravel::abort(500)) };
            let art = self.artwork(airing, detail, &images).await;
            if let Some(program) = guide_program(station, airing, detail, art) {
                programs.push(program);
            }
        }
        Ok(programs)
    }

    /// The programme's artwork as Jellyfin's SetProgramImages picks it, each address made usable by `resolve`.
    async fn artwork(&mut self, airing: &ScheduledProgram, detail: &Details, images: &[ShowImages]) -> [Option<String>; 3] {
        if !(will_be_cached(airing) && detail.has_image_artwork) {
            return [None, None, None];
        }
        let program_id = airing.program_id.as_deref().unwrap_or_default();
        let icon = guide_image(program_id, images, Some("yes"), 2.0 / 3.0).or_else(|| guide_image(program_id, images, None, 2.0 / 3.0));
        let thumb = guide_image(program_id, images, Some("yes"), 16.0 / 9.0).filter(|t| Some(t) != icon.as_ref());
        let backdrop = guide_image(program_id, images, Some("no"), 16.0 / 9.0);
        [self.resolve(icon).await, self.resolve(thumb).await, self.resolve(backdrop).await]
    }

    /// An absolute address is kept; a relative one is downloaded once into the local cache, and an address SD answered
    /// IMAGE_NOT_FOUND for is not asked again.
    async fn resolve(&mut self, uri: Option<String>) -> Option<String> {
        let uri = uri?;
        if uri.to_ascii_lowercase().contains("http") {
            return Some(uri);
        }
        let name = self.account.username;
        let known = MEMORY.lock().unwrap().get(name).map(|m| (m.images.get(&uri).cloned(), m.rejected.contains(&uri)));
        match known {
            Some((Some(path), _)) => return Some(path),
            Some((None, true)) => return None,
            _ => {}
        }
        let bytes = client::get(format!("{API}/image/{uri}?token={}", self.token)).await.ok()?.bytes().to_vec();
        if let Ok(image) = crate::jellyfin::api::images::store_bytes(bytes.clone(), "Primary", &logo_tag(&uri)).await {
            MEMORY.lock().unwrap().entry(name.to_owned()).or_default().images.insert(uri, image.path.clone());
            return Some(image.path);
        }
        let value: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if code(&value) == IMAGE_NOT_FOUND {
            let mut memory = MEMORY.lock().unwrap();
            let rejected = &mut memory.entry(name.to_owned()).or_default().rejected;
            if rejected.len() < MAX_REJECTED_IMAGES {
                rejected.insert(uri);
            }
        }
        None
    }

    /// The artwork index of the programmes, or none once the account's image limit was hit on `day` (UTC); a failed batch keeps the ones before it.
    async fn images(&mut self, ids: &[String], day: &str) -> Vec<ShowImages> {
        let mut found = Vec::new();
        if ids.is_empty() || MEMORY.lock().unwrap().get(self.account.username).and_then(|m| m.image_limit.as_deref()) == Some(day) {
            return found;
        }
        for batch in ids.chunks(MAX_IMAGE_PROGRAMS_PER_REQUEST) {
            let Ok(value) = self.call(|t| client::post(format!("{API}/metadata/programs/")).json(batch).header("token", t)).await else { break };
            let Ok(shows) = parse::<Vec<ShowImages>>(value) else { break };
            let limited = shows.iter().any(|s| s.code.is_some_and(|c| IMAGE_LIMIT_CODES.contains(&c)));
            found.extend(shows.into_iter().filter(|s| s.code.unwrap_or(0) == 0));
            if limited {
                MEMORY.lock().unwrap().entry(self.account.username.to_owned()).or_default().image_limit = Some(day.to_owned());
                break;
            }
        }
        found
    }
}

/// The dates (UTC, `YYYY-MM-DD`) of the guide window: today and the guide days after it.
fn guide_dates() -> Vec<String> {
    let now = laravel::now().timestamp().as_second();
    (0..=GUIDE_DAYS).filter_map(|day| Timestamp::from_second(now + day * 86_400).ok()).map(|t| t.to_string()[..10].to_owned()).collect()
}

/// The channel number a map entry shows: its logical number, else its channel, else its ATSC pair; leading zeros go.
fn channel_number(map: &Map) -> String {
    let number = map.logical_channel_number.clone().filter(|n| !n.trim().is_empty()).or_else(|| map.channel.clone().filter(|n| !n.trim().is_empty()));
    number.unwrap_or_else(|| format!("{}.{}", map.atsc_major, map.atsc_minor)).trim_start_matches('0').to_owned()
}

/// Whether the airing ends inside the image window, as Jellyfin's `WillBeImageCached`.
fn will_be_cached(airing: &ScheduledProgram) -> bool {
    let Some(start) = airing.air_date_time.as_deref().and_then(|s| s.parse::<Timestamp>().ok()) else { return false };
    start.as_second() + airing.duration < laravel::now().timestamp().as_second() + IMAGE_CACHE_DAYS * 86_400
}

/// Jellyfin's `GetProgramImage`: the artwork nearest the aspect, the widest first on a tie; `text` is the flag ("yes" or "no"), None takes all.
/// A relative address is downloaded by `Session::resolve`, with the account's token.
fn guide_image(program_id: &str, images: &[ShowImages], text: Option<&str>, aspect: f64) -> Option<String> {
    let show = images.iter().find(|s| s.program_id.as_deref().is_some_and(|p| program_id.starts_with(p)))?;
    show.data
        .iter()
        .filter(|i| text.is_none_or(|t| i.text.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(t))))
        .filter(|i| i.uri.as_deref().is_some_and(|u| !u.trim().is_empty()))
        .min_by(|a, b| aspect_gap(a, aspect).total_cmp(&aspect_gap(b, aspect)).then(dimension(&b.height).cmp(&dimension(&a.height))))
        .and_then(|i| i.uri.clone())
}

fn dimension(value: &Option<String>) -> i64 {
    value.as_deref().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

fn aspect_gap(image: &Image, aspect: f64) -> f64 {
    let (width, height) = (dimension(&image.width), dimension(&image.height));
    let ratio = if width == 0 || height == 0 { 0.0 } else { width as f64 / height as f64 };
    (aspect - ratio).abs()
}

/// A scheduled airing with its details, as Jellyfin's `GetProgram`: no start, no programme; the id keeps the start.
fn guide_program(station: &str, airing: &ScheduledProgram, detail: &Details, art: [Option<String>; 3]) -> Option<GuideProgram> {
    let start: Timestamp = airing.air_date_time.as_deref()?.parse().ok()?;
    let stop = Timestamp::from_second(start.as_second() + airing.duration).ok()?;
    let entity = detail.entity_type.as_deref().unwrap_or_default();
    let program_id = airing.program_id.as_deref().unwrap_or_default();
    let genres: Vec<String> = detail.genres.iter().map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()).collect();
    let has_genre = |name: &str| genres.iter().any(|g| g.eq_ignore_ascii_case(name));
    let episode = detail.metadata.iter().find_map(|m| m.gracenote.as_ref());
    let movie = entity.eq_ignore_ascii_case("movie");
    let series = entity.eq_ignore_ascii_case("episode") || (program_id.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("SH")) && program_id.len() >= 14);
    let year = detail.movie.as_ref().and_then(|m| m.year.as_deref()).and_then(|y| y.parse().ok()).or_else(|| detail.original_air_date.as_deref().and_then(|d| d.get(..4)?.parse().ok()));
    let [icon, thumb, backdrop] = art;
    Some(GuideProgram {
        channel: station.to_owned(),
        start,
        stop,
        title: detail.titles.first().and_then(|t| t.title120.clone()).unwrap_or_else(|| "Unknown".into()),
        sub_title: detail.episode_title150.clone(),
        desc: detail.descriptions.as_ref().and_then(|d| d.description1000.first().or(d.description100.first())).and_then(|t| t.description.clone()),
        categories: genres.clone(),
        season: episode.filter(|_| series).and_then(|e| e.season),
        episode: episode.filter(|_| series).and_then(|e| e.episode).filter(|n| *n > 0),
        year,
        is_repeat: airing.new.is_none(),
        is_live: airing.live_tape_delay.as_deref().is_some_and(|d| d.eq_ignore_ascii_case("live")),
        is_premiere: airing.premiere || airing.is_premiere_or_finale.as_deref().is_some_and(|p| p.contains("premiere")),
        icon,
        thumb,
        backdrop,
        logo: None,
        community_rating: None,
        rating: detail.content_rating.first().and_then(|r| r.code.as_deref()).map(|c| c.replace("TV", "TV-").replace("--", "-")).filter(|c| !["n/a", "approved", "not rated", "passed"].contains(&c.to_ascii_lowercase().as_str())),
        kinds: Kinds {
            movie,
            series,
            news: has_genre("news"),
            sports: entity.eq_ignore_ascii_case("sports"),
            kids: detail.audience.as_deref().is_some_and(|a| a.eq_ignore_ascii_case("children")) || has_genre("children"),
        },
    })
}
