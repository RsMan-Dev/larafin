//! ListenBrainz's API over `host::fetch`: the user's token in the Authorization header, JSON in and out.

use std::fmt;

use larafin_sdk::{Request, host};
use serde_json::{Value, json};

const API: &str = "https://api.listenbrainz.org/1";
const USER_AGENT: &str = concat!("larafin/", env!("CARGO_PKG_VERSION"), " (https://github.com/RsMan-Dev/larafin)");
/// ListenBrainz's documented limit, one call a second: each call waits its turn under it rather than meet a 429.
const RATE: (u32, u32) = (1, 1);

/// Why a call failed: `Retry` when it may be sent again, `Revoked` when the token no longer works.
#[derive(Debug)]
pub enum Failure {
    Retry(String),
    Revoked,
    Failed(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Retry(m) | Failure::Failed(m) => f.write_str(m),
            Failure::Revoked => f.write_str("token revoked"),
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure::Failed(message)
    }
}

/// The JSON body of an answer, or why it failed.
pub fn answer(status: u16, body: &[u8]) -> Result<Value, Failure> {
    match status {
        200..=299 => Ok(serde_json::from_slice(body).unwrap_or(Value::Null)),
        401 => Err(Failure::Revoked),
        429 | 500..=599 => Err(Failure::Retry(format!("ListenBrainz HTTP {status}"))),
        _ => Err(Failure::Failed(format!("ListenBrainz HTTP {status}"))),
    }
}

/// The request with the user's token, and the agent ListenBrainz asks every client to name itself with.
fn signed(request: Request, token: &str) -> Request {
    request.with_header("Authorization", &format!("Token {token}")).with_header("user-agent", USER_AGENT)
}

fn call(request: Request, token: &str) -> Result<Value, Failure> {
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err(Failure::Retry("ListenBrainz busy: no turn within 20 s".into()));
    }
    let sent = host::fetch(&signed(request, token)).map_err(Failure::Retry)?;
    answer(sent.status, &sent.body)
}

/// The user name of `token`, when ListenBrainz knows it.
pub fn validate(token: &str) -> Result<Option<String>, Failure> {
    let body = call(Request::get(&format!("{API}/validate-token")), token)?;
    Ok(body["valid"].as_bool().filter(|v| *v).and_then(|_| body["user_name"].as_str().map(str::to_owned)))
}

/// Sends `payload` as `kind`: `playing_now`, `single` or `import`.
pub fn submit(token: &str, kind: &str, payload: Vec<Value>) -> Result<(), Failure> {
    call(Request::post_json(&format!("{API}/submit-listens"), &json!({ "listen_type": kind, "payload": payload })), token).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_token_is_revoked_and_a_busy_service_is_retried() {
        assert!(matches!(answer(401, b""), Err(Failure::Revoked)));
        assert!(matches!(answer(429, b""), Err(Failure::Retry(_))));
        assert!(matches!(answer(503, b""), Err(Failure::Retry(_))));
        assert!(matches!(answer(400, b""), Err(Failure::Failed(_))));
        assert_eq!(answer(200, br#"{"valid":true}"#).unwrap()["valid"], true);
    }

    #[test]
    fn every_call_names_its_agent_and_carries_the_token() {
        let request = signed(Request::get(&format!("{API}/validate-token")), "t1");
        assert!(request.headers.iter().any(|(n, v)| n == "user-agent" && v == USER_AGENT));
        assert!(request.headers.iter().any(|(n, v)| n == "Authorization" && v == "Token t1"));
    }
}
