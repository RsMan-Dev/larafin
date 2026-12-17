//! Simkl's API over `host::fetch`, each user's token in the extension's store, and the ids of titles.

use std::collections::HashMap;

use larafin_sdk::{Request, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API: &str = "https://api.simkl.com";
const APP: &str = concat!("app-name=larafin&app-version=", env!("CARGO_PKG_VERSION"));
const USER_AGENT: &str = concat!("larafin/", env!("CARGO_PKG_VERSION"), " (https://github.com/RsMan-Dev/larafin)");

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub client_id: String,
}

impl Settings {
    pub fn configured(&self) -> bool {
        !self.client_id.is_empty()
    }
}

/// A title's ids on Simkl, or in Jellyfin's ProviderIds.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Ids {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imdb: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmdb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tvdb: Option<u64>,
}

impl Ids {
    pub fn of(provider: &HashMap<String, String>) -> Self {
        Ids { imdb: provider.get("Imdb").filter(|v| !v.is_empty()).cloned(), tmdb: provider.get("Tmdb").and_then(|v| v.parse().ok()), tvdb: provider.get("Tvdb").and_then(|v| v.parse().ok()) }
    }

    /// Simkl's `ids` object; `None` when there is no id.
    pub fn json(&self) -> Option<Value> {
        let ids = serde_json::to_value(self).ok()?;
        ids.as_object().is_some_and(|m| !m.is_empty()).then_some(ids)
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A call to Simkl, answered with its status and body. Simkl's error text is never shown: callers name the status only.
/// Simkl's documented limits: GET 10 a second, POST 1 a second.
const GET: (u32, u32) = (10, 1);
const POST: (u32, u32) = (1, 1);

pub fn call(settings: &Settings, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Response, String> {
    let (key, (max, seconds)) = if method == "POST" { ("post", POST) } else { ("get", GET) };
    if !host::wait_turn(key, max, seconds, 20) {
        return Err("Simkl busy: no turn within 20 s".into());
    }
    host::fetch(&request(settings, method, path, token, body)?)
}

fn request(settings: &Settings, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Request, String> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let url = format!("{API}{path}{sep}{APP}");
    let mut request = Request::get(&url).with_header("simkl-api-key", &settings.client_id).with_header("user-agent", USER_AGENT);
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

/// The JSON of a successful answer; any other status is an error naming only that status.
pub fn read<T: serde::de::DeserializeOwned>(answer: Response) -> Result<T, String> {
    if answer.status != 200 {
        return Err(format!("Simkl HTTP {}", answer.status));
    }
    serde_json::from_slice(&answer.body).map_err(|e| e.to_string())
}

/// What became of marks sent to Simkl: kept for a later send, refused for good, or not found on Simkl (titles named).
pub enum Outcome {
    Sent,
    Retry(String),
    Refused(u16),
    Missing(String),
}

/// Whether a status refusal may be sent again: a rate limit (429) or a 5xx.
pub fn retried(status: u16) -> bool {
    status == 429 || status >= 500
}

/// Whether a 400 is Simkl's write rate limit (`RATE_LIMIT`), which may be sent again.
pub fn rate_limited(status: u16, body: &[u8]) -> bool {
    status == 400 && serde_json::from_slice::<Value>(body).is_ok_and(|v| v["error"] == "RATE_LIMIT")
}

/// The titles listed under `not_found` in an answer: a 2xx alone does not mean the marks were added.
pub fn missing(body: &[u8]) -> Vec<String> {
    let Ok(answer) = serde_json::from_slice::<Value>(body) else { return Vec::new() };
    answer["not_found"]
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(_, list)| list.as_array().into_iter().flatten())
        .map(|entry| entry["title"].as_str().map_or_else(|| entry["ids"].to_string(), str::to_owned))
        .collect()
}

/// Whether Simkl refuses the client ID itself: its answer to a call that carries it.
pub fn key_refused(status: u16) -> bool {
    matches!(status, 401 | 403)
}

/// Posts a `/sync/history` body. A network failure, a 429, a 5xx or a rate limit may be sent again; any other refusal is final.
pub fn send_history(settings: &Settings, token: &str, body: &Value) -> Outcome {
    match call(settings, "POST", "/sync/history", Some(token), Some(body)) {
        Ok(a) if (200..300).contains(&a.status) => {
            let titles = missing(&a.body);
            if titles.is_empty() { Outcome::Sent } else { Outcome::Missing(titles.join(", ")) }
        }
        Ok(a) if retried(a.status) || rate_limited(a.status, &a.body) => Outcome::Retry(format!("Simkl HTTP {}", a.status)),
        Ok(a) => Outcome::Refused(a.status),
        Err(e) => Outcome::Retry(e),
    }
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

/// The user's token; it does not expire.
pub fn token(user: &str) -> Option<String> {
    host::get(&key(user)).and_then(|b| String::from_utf8(b).ok())
}

pub fn save(user: &str, token: &str) {
    host::set(&key(user), token.as_bytes());
}

pub fn forget(user: &str) {
    host::delete(&key(user));
}

/// The users who linked an account, by id.
pub fn linked_users() -> Vec<String> {
    host::keys("user:").into_iter().filter_map(|k| k.strip_prefix("user:").map(str::to_owned)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_come_from_provider_ids_and_only_the_present_ones_are_sent() {
        let provider: HashMap<String, String> = [("Imdb", "tt0137523"), ("Tvdb", "x")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        assert_eq!(Ids::of(&provider), Ids { imdb: Some("tt0137523".into()), tmdb: None, tvdb: None });
        assert_eq!(Ids::of(&provider).json(), Some(json!({ "imdb": "tt0137523" })));
        assert_eq!(Ids::default().json(), None);
    }

    #[test]
    fn a_rate_limit_is_retried_like_a_server_error() {
        assert!(retried(429));
        assert!(retried(503));
        assert!(!retried(401));
        assert!(!retried(422));
        assert!(rate_limited(400, br#"{"error":"RATE_LIMIT"}"#));
        assert!(!rate_limited(400, br#"{"error":"wrong_parameter"}"#));
        assert!(!rate_limited(422, br#"{"error":"RATE_LIMIT"}"#));
    }

    #[test]
    fn a_title_not_found_is_not_sent() {
        let answer = br#"{"added":{"movies":0,"shows":0,"episodes":0},"not_found":{"movies":[{"ids":{"imdb":"tt0000000"}}],"shows":[],"episodes":[]}}"#;
        assert_eq!(missing(answer), [r#"{"imdb":"tt0000000"}"#]);
        assert!(missing(br#"{"added":{"movies":1},"not_found":{"movies":[],"shows":[],"episodes":[]}}"#).is_empty());
    }

    #[test]
    fn every_call_names_its_app_and_agent() {
        let request = request(&Settings::default(), "GET", "/oauth/pin?client_id=k", None, None).unwrap();
        assert_eq!(request.param("client_id").as_deref(), Some("k"));
        assert_eq!(request.param("app-name").as_deref(), Some("larafin"));
        assert!(request.headers.iter().any(|(n, v)| n == "user-agent" && v == USER_AGENT));
    }
}
