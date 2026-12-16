//! Simkl's API over `host::fetch`, each user's token in the extension's store, and the ids of titles.

use std::collections::HashMap;

use larafin_sdk::{Request, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API: &str = "https://api.simkl.com";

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
pub fn call(settings: &Settings, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Response, String> {
    let mut request = Request::get(&format!("{API}{path}")).with_header("simkl-api-key", &settings.client_id);
    request.method = method.into();
    request = request.with_header("content-type", "application/json");
    if let Some(token) = token {
        request = request.with_header("authorization", &format!("Bearer {token}"));
    }
    if let Some(body) = body {
        request.body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    }
    host::fetch(&request)
}

/// The JSON of a successful answer; any other status is an error naming only that status.
pub fn read<T: serde::de::DeserializeOwned>(answer: Response) -> Result<T, String> {
    if answer.status != 200 {
        return Err(format!("Simkl HTTP {}", answer.status));
    }
    serde_json::from_slice(&answer.body).map_err(|e| e.to_string())
}

/// What became of marks sent to Simkl: kept for a later send, or refused for good.
pub enum Outcome {
    Sent,
    Retry(String),
    Refused(u16),
}

/// Whether a status refusal may be sent again: a rate limit (429) or a 5xx.
pub fn retried(status: u16) -> bool {
    status == 429 || status >= 500
}

/// Whether Simkl refuses the client ID itself: its answer to a call that carries it.
pub fn key_refused(status: u16) -> bool {
    matches!(status, 401 | 403)
}

/// Posts a `/sync/history` body. A network failure, a 429 or a 5xx may be sent again; any other refusal is final.
pub fn send_history(settings: &Settings, token: &str, body: &Value) -> Outcome {
    match call(settings, "POST", "/sync/history", Some(token), Some(body)) {
        Ok(a) if (200..300).contains(&a.status) => Outcome::Sent,
        Ok(a) if retried(a.status) => Outcome::Retry(format!("Simkl HTTP {}", a.status)),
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
    }
}
