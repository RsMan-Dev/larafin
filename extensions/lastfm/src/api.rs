//! Last.fm's API 2.0 over `host::fetch`: every call is signed and posted as a form, and answers JSON.

use std::collections::BTreeMap;
use std::fmt;

use larafin_sdk::{Request, host};
use serde::Deserialize;
use serde_json::Value;

use crate::md5;

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const AUTH: &str = "https://www.last.fm/api/auth/";
const USER_AGENT: &str = concat!("larafin/", env!("CARGO_PKG_VERSION"), " (https://github.com/RsMan-Dev/larafin)");
/// Last.fm asks to avoid several calls a second: 5 a second, each waiting its turn rather than meet a 429.
const RATE: (u32, u32) = (5, 1);

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub api_key: String,
    pub shared_secret: String,
}

impl Settings {
    pub fn configured(&self) -> bool {
        !self.api_key.is_empty() && !self.shared_secret.is_empty()
    }
}

/// Why a call failed: `Unreachable` when it may be sent again, `Revoked` when the session is no longer valid, `Key` when Last.fm refuses the API key, `Refused` when Last.fm answered no.
#[derive(Debug)]
pub enum Failure {
    Unreachable(String),
    Revoked(String),
    Key(String),
    Refused(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Unreachable(m) | Failure::Revoked(m) | Failure::Key(m) | Failure::Refused(m) => f.write_str(m),
        }
    }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> String {
        failure.to_string()
    }
}

/// The `api_sig` of parameters: each name and value joined in name order, then the shared secret; MD5, hexadecimal.
pub fn sign(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut text: String = params.iter().map(|(k, v)| format!("{k}{v}")).collect();
    text.push_str(secret);
    md5::hex(text.as_bytes())
}

/// A signed call of `method` with `params`, as `session`'s user when given; its JSON answer, or why it failed.
pub fn call(settings: &Settings, method: &str, params: Vec<(String, String)>, session: Option<&str>) -> Result<Value, Failure> {
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err(Failure::Unreachable("Last.fm busy: no turn within 20 s".into()));
    }
    let answer = host::fetch(&request(settings, method, params, session)).map_err(Failure::Unreachable)?;
    reply(answer.status, &answer.body)
}

/// The signed form of a call, posted with the agent Last.fm asks every client to name itself with.
fn request(settings: &Settings, method: &str, params: Vec<(String, String)>, session: Option<&str>) -> Request {
    let mut signed: BTreeMap<String, String> = params.into_iter().collect();
    signed.insert("api_key".into(), settings.api_key.clone());
    signed.insert("method".into(), method.into());
    if let Some(key) = session {
        signed.insert("sk".into(), key.into());
    }
    let mut form: Vec<String> = signed.iter().map(|(k, v)| format!("{}={}", larafin_sdk::encode(k), larafin_sdk::encode(v))).collect();
    form.push(format!("api_sig={}", sign(&signed, &settings.shared_secret)));
    form.push("format=json".into());
    let mut request = Request::get(API).with_header("content-type", "application/x-www-form-urlencoded").with_header("user-agent", USER_AGENT);
    request.method = "POST".into();
    request.body = form.join("&").into_bytes();
    request
}

/// Last.fm's answer by its `error` code, else its HTTP status: 9 unlinks, 11, 16, 29 and 5xx may be sent again.
fn reply(status: u16, bytes: &[u8]) -> Result<Value, Failure> {
    let body: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    let code = body.get("error").and_then(Value::as_u64);
    let message = match code {
        Some(code) => format!("Last.fm error {code}: {}", body["message"].as_str().unwrap_or_default()),
        None => format!("Last.fm HTTP {status}"),
    };
    match (code, status) {
        (None, 200..=299) => Ok(body),
        (Some(9), _) => Err(Failure::Revoked(message)),
        (Some(10 | 26), _) => Err(Failure::Key(message)),
        (Some(11 | 16 | 29), _) | (_, 500..=599) => Err(Failure::Unreachable(message)),
        _ => Err(Failure::Refused(message)),
    }
}

/// The page where the user approves larafin; Last.fm sends the browser back to `callback` with a `token`.
pub fn sign_in_url(settings: &Settings, callback: &str) -> String {
    format!("{AUTH}?api_key={}&cb={}", larafin_sdk::encode(&settings.api_key), larafin_sdk::encode(callback))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_is_the_md5_of_the_sorted_pairs_and_the_secret() {
        let params: BTreeMap<String, String> = [("api_key", "test_key"), ("method", "auth.getSession"), ("token", "tok")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        // "api_keytest_keymethodauth.getSessiontokentok" + "secret", checked with md5sum
        assert_eq!(sign(&params, "secret"), "5cba657107ad5bb8f5322e23a884eb56");
    }

    #[test]
    fn last_fm_error_codes_are_classified() {
        let code = |status: u16, error: u64| reply(status, format!(r#"{{"error":{error},"message":"m"}}"#).as_bytes());
        assert!(matches!(code(200, 9), Err(Failure::Revoked(_))));
        assert!(matches!(code(200, 11), Err(Failure::Unreachable(_))));
        assert!(matches!(code(503, 16), Err(Failure::Unreachable(_))));
        assert!(matches!(code(200, 29), Err(Failure::Unreachable(_))));
        assert!(matches!(code(200, 10), Err(Failure::Key(_))));
        assert!(matches!(code(200, 26), Err(Failure::Key(_))));
        assert!(matches!(code(200, 6), Err(Failure::Refused(_))));
        assert!(matches!(reply(502, b""), Err(Failure::Unreachable(_))));
        assert!(matches!(reply(404, b""), Err(Failure::Refused(_))));
        assert!(reply(200, br#"{"ok":1}"#).is_ok());
    }

    #[test]
    fn every_call_names_its_agent_and_is_posted_signed() {
        let settings = Settings { api_key: "k1".into(), shared_secret: "s".into() };
        let request = request(&settings, "track.scrobble", vec![("artist".into(), "A".into())], Some("sk1"));
        assert!(request.headers.iter().any(|(n, v)| n == "user-agent" && v == USER_AGENT));
        let body = String::from_utf8(request.body).unwrap();
        assert!(body.contains("method=track.scrobble") && body.contains("sk=sk1"));
        assert!(body.ends_with("&format=json"));
    }

    #[test]
    fn the_sign_in_url_carries_the_key_and_the_encoded_callback() {
        let settings = Settings { api_key: "k1".into(), shared_secret: "s".into() };
        assert_eq!(sign_in_url(&settings, "https://l.example/a?state=x"), "https://www.last.fm/api/auth/?api_key=k1&cb=https%3A%2F%2Fl.example%2Fa%3Fstate%3Dx");
    }
}
