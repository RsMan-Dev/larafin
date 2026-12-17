//! Trakt's API v2 over `host::fetch`, and each user's tokens in the extension's store.

use std::collections::HashMap;

use larafin_sdk::{Request, Response, host};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const API: &str = "https://api.trakt.tv";
const USER_AGENT: &str = concat!("larafin/", env!("CARGO_PKG_VERSION"), " (https://github.com/RsMan-Dev/larafin)");
const REDIRECT: &str = "urn:ietf:wg:oauth:2.0:oob";
/// A token is renewed this many seconds before it expires.
const MARGIN: u64 = 300;
/// Tries for the renewal lock, a pause between them.
const LOCK_TRIES: u32 = 4;
const LOCK_PAUSE_MS: u64 = 250;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub client_id: String,
    pub client_secret: String,
}

impl Settings {
    pub fn configured(&self) -> bool {
        !self.client_id.is_empty() && !self.client_secret.is_empty()
    }
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
}

#[derive(Deserialize)]
pub struct Grant {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}

impl Tokens {
    pub fn from_grant(grant: Grant) -> Self {
        Tokens { access_token: grant.access_token, refresh_token: grant.refresh_token, expires_at: now() + grant.expires_in }
    }
}

/// A title's ids on Trakt, or in Jellyfin's ProviderIds. Matching is by any one of them.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Clone)]
#[serde(default)]
pub struct Ids {
    pub imdb: Option<String>,
    pub tmdb: Option<u64>,
    pub tvdb: Option<u64>,
}

impl Ids {
    pub fn of(provider: &HashMap<String, String>) -> Self {
        Ids { imdb: provider.get("Imdb").filter(|v| !v.is_empty()).cloned(), tmdb: provider.get("Tmdb").and_then(|v| v.parse().ok()), tvdb: provider.get("Tvdb").and_then(|v| v.parse().ok()) }
    }

    /// Trakt's `ids` object; `None` when there is no id to match on.
    pub fn json(&self) -> Option<Value> {
        let ids: serde_json::Map<String, Value> = [("imdb", json!(self.imdb)), ("tmdb", json!(self.tmdb)), ("tvdb", json!(self.tvdb))]
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        (!ids.is_empty()).then_some(Value::Object(ids))
    }

    pub fn keys(&self) -> Vec<String> {
        [self.imdb.as_ref().map(|v| format!("imdb:{v}")), self.tmdb.map(|v| format!("tmdb:{v}")), self.tvdb.map(|v| format!("tvdb:{v}"))]
            .into_iter()
            .flatten()
            .collect()
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether a token ending at `expires_at` must be renewed before it is used.
pub fn stale(expires_at: u64, now: u64) -> bool {
    now + MARGIN >= expires_at
}

/// A call to Trakt, answered with its status and body. Trakt's error text is never shown: callers name the status only.
/// Trakt's documented limits: GET 1000 every 300 seconds, POST/PUT/DELETE 1 a second.
const GET: (u32, u32) = (1000, 300);
const WRITE: (u32, u32) = (1, 1);

pub fn call(settings: &Settings, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Response, String> {
    let (key, (max, seconds)) = if method == "GET" { ("get", GET) } else { ("write", WRITE) };
    if !host::wait_turn(key, max, seconds, 20) {
        return Err("Trakt busy: no turn within 20 s".into());
    }
    host::fetch(&request(settings, method, path, token, body)?)
}

fn request(settings: &Settings, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Request, String> {
    let mut request = Request::get(&format!("{API}{path}")).with_header("trakt-api-version", "2").with_header("trakt-api-key", &settings.client_id).with_header("user-agent", USER_AGENT);
    request.method = method.into();
    request = request.with_header("content-type", "application/json");
    if let Some(token) = token {
        request = request.with_header("authorization", &format!("Bearer {token}"));
    }
    if let Some(body) = body {
        request.body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    }
    Ok(request)
}

/// Whether Trakt refuses the client ID or secret itself: its answer to a call that carries them.
pub fn key_refused(status: u16) -> bool {
    matches!(status, 401 | 403)
}

/// The JSON of a successful answer; any other status is an error naming only that status.
pub fn read<T: DeserializeOwned>(answer: Response) -> Result<T, String> {
    if answer.status != 200 {
        return Err(format!("Trakt HTTP {}", answer.status));
    }
    serde_json::from_slice(&answer.body).map_err(|e| e.to_string())
}

pub fn get<T: DeserializeOwned>(settings: &Settings, path: &str, token: &str) -> Result<T, String> {
    read(call(settings, "GET", path, Some(token), None)?)
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

pub fn tokens(user: &str) -> Option<Tokens> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn save(user: &str, tokens: &Tokens) {
    host::set(&key(user), &serde_json::to_vec(tokens).unwrap_or_default());
}

pub fn forget(user: &str) {
    host::delete(&key(user));
}

/// The users who linked an account, by id.
pub fn linked_users() -> Vec<String> {
    host::keys("user:").into_iter().filter_map(|k| k.strip_prefix("user:").map(str::to_owned)).collect()
}

/// The user's access token, renewed first when it is about to expire; `None` when the user has not linked or Trakt refused the renewal.
pub fn access(settings: &Settings, user: &str) -> Result<Option<String>, String> {
    let Some(current) = tokens(user) else { return Ok(None) };
    if !stale(current.expires_at, now()) {
        return Ok(Some(current.access_token));
    }
    let key = format!("refresh:{user}");
    // Another call holds the lock: it renews the tokens, so they are read again instead of renewed.
    let owner = (0..LOCK_TRIES).find_map(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(LOCK_PAUSE_MS));
        }
        host::lock(&key, 30)
    });
    let Some(owner) = owner else {
        return match tokens(user) {
            Some(t) if !stale(t.expires_at, now()) => Ok(Some(t.access_token)),
            Some(_) => Err("Trakt renewal in progress".into()),
            None => Ok(None),
        };
    };
    let renewed = renew(settings, user);
    host::unlock(&key, &owner);
    Ok(renewed?.map(|t| t.access_token))
}

/// Renews the tokens under the lock: a refresh token is used once, so the stored ones are read again first.
fn renew(settings: &Settings, user: &str) -> Result<Option<Tokens>, String> {
    let Some(current) = tokens(user) else { return Ok(None) };
    if !stale(current.expires_at, now()) {
        return Ok(Some(current));
    }
    let body = json!({ "refresh_token": current.refresh_token,"client_id": settings.client_id, "client_secret": settings.client_secret, "redirect_uri": REDIRECT, "grant_type": "refresh_token" });
    let answer = call(settings, "POST", "/oauth/token", None, Some(&body))?;
    if refused(answer.status, &answer.body) {
        forget(user);
        return Ok(None);
    }
    let fresh = Tokens::from_grant(read(answer)?);
    save(user, &fresh);
    Ok(Some(fresh))
}

/// Whether Trakt refuses the refresh token for good: a 400 or 401 whose `error` is `invalid_grant`.
/// Any other refusal (a 401 about the client id and secret, a 5xx, a missing `error`) ends no link.
pub fn refused(status: u16, body: &[u8]) -> bool {
    let error = serde_json::from_slice::<Value>(body).ok().and_then(|v| v.get("error").cloned());
    matches!(status, 400 | 401) && error.is_some_and(|e| e == "invalid_grant")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_renewed_five_minutes_before_it_expires() {
        assert!(!stale(1000, 600));
        assert!(stale(1000, 700));
        assert!(stale(1000, 1000));
    }

    #[test]
    fn only_a_refusal_of_the_refresh_token_ends_the_link() {
        assert!(refused(400, br#"{"error":"invalid_grant"}"#));
        assert!(refused(401, br#"{"error":"invalid_grant"}"#));
        assert!(!refused(400, b""));
        assert!(!refused(400, br#"{"error":"invalid_request"}"#));
        assert!(!refused(401, b""));
        assert!(!refused(401, br#"{"error":"invalid_client"}"#));
        assert!(!refused(500, br#"{"error":"invalid_grant"}"#));
        assert!(!refused(429, b"") && !refused(500, b"") && !refused(200, b""));
    }

    #[test]
    fn every_call_names_its_agent() {
        let request = request(&Settings::default(), "GET", "/x", None, None).unwrap();
        assert!(request.headers.iter().any(|(n, v)| n == "user-agent" && v == USER_AGENT));
    }

    #[test]
    fn ids_come_from_provider_ids_and_match_on_any() {
        let provider: HashMap<String, String> = [("Imdb", "tt0137523"), ("Tmdb", "550"), ("Tvdb", "x")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        let ids = Ids::of(&provider);
        assert_eq!(ids, Ids { imdb: Some("tt0137523".into()), tmdb: Some(550), tvdb: None });
        assert_eq!(ids.keys(), ["imdb:tt0137523", "tmdb:550"]);
        assert_eq!(Ids::default().json(), None);
    }
}
