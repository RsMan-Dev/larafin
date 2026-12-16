//! The signed-in user's link to Simkl, by Simkl's PIN: the code is shown to the user, and the pending one is kept here.

use larafin_sdk::{LogLevel, Response, encode, host};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::queue;
use crate::simkl::{self, Settings, now};

#[derive(Deserialize)]
struct Pin {
    user_code: String,
    verification_url: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    user_code: String,
    expires_at: u64,
}

#[derive(Deserialize)]
struct Answer {
    result: String,
    access_token: Option<String>,
}

fn pending_key(user: &str) -> String {
    format!("pending:{user}")
}

fn pending(user: &str) -> Option<Pending> {
    host::get(&pending_key(user)).and_then(|b| serde_json::from_slice(&b).ok())
}

/// Asks Simkl for a PIN the user enters on its site; the answer is the code to show and how often to poll.
pub fn start(settings: &Settings, user: &str) -> Result<Response, String> {
    let path = format!("/oauth/pin?client_id={}", encode(&settings.client_id));
    let answer = simkl::call(settings, "GET", &path, None, None)?;
    if simkl::key_refused(answer.status) {
        return Ok(Response::text(400, "Simkl does not take this client ID"));
    }
    let pin: Pin = simkl::read(answer)?;
    let waiting = Pending { user_code: pin.user_code.clone(), expires_at: now() + pin.expires_in };
    host::set(&pending_key(user), &serde_json::to_vec(&waiting).map_err(|e| e.to_string())?);
    Ok(Response::json(&json!({ "user_code": pin.user_code, "verification_url": pin.verification_url, "interval": pin.interval })))
}

/// The token once Simkl answers `OK`; `None` while the user has not entered the code.
fn approved(body: &[u8]) -> Result<Option<String>, String> {
    let answer: Answer = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    Ok(answer.access_token.filter(|_| answer.result == "OK"))
}

/// Whether the user entered the code: `pending` until then. Simkl's refusals end the attempt.
pub fn poll(settings: &Settings, user: &str) -> Result<Response, String> {
    let Some(waiting) = pending(user) else { return Ok(Response::text(404, "no link in progress")) };
    if waiting.expires_at <= now() {
        host::delete(&pending_key(user));
        return Ok(Response::text(410, "the code expired"));
    }
    let path = format!("/oauth/pin/{}?client_id={}", encode(&waiting.user_code), encode(&settings.client_id));
    let answer = match simkl::call(settings, "GET", &path, None, None) {
        Ok(answer) => answer,
        Err(e) => {
            host::log(LogLevel::Warn, &format!("poll: {e}"));
            return Ok(awaiting());
        }
    };
    if simkl::retried(answer.status) {
        return Ok(awaiting());
    }
    if simkl::key_refused(answer.status) {
        host::delete(&pending_key(user));
        return Ok(Response::text(400, "Simkl does not take this client ID"));
    }
    if answer.status != 200 {
        host::delete(&pending_key(user));
        return Ok(Response::text(403, &format!("Simkl HTTP {}", answer.status)));
    }
    match approved(&answer.body)? {
        Some(token) => {
            simkl::save(user, &token);
            host::delete(&pending_key(user));
            Ok(Response::json(&json!({ "pending": false })))
        }
        None => Ok(awaiting()),
    }
}

/// The answer while the code is still awaited: a network failure or a rate limit or 5xx from Simkl does not end the attempt.
fn awaiting() -> Response {
    Response::json(&json!({ "pending": true }))
}

/// Forgets the token and the marks waiting for it here; Simkl has no revocation, so the token stays valid there.
pub fn unlink(user: &str) -> Response {
    simkl::forget(user);
    queue::forget(user);
    host::delete(&pending_key(user));
    Response::json(&json!({ "linked": false }))
}

pub fn status(user: &str, settings: &Settings) -> Response {
    if !settings.configured() {
        return Response::text(503, "Simkl is not set up");
    }
    Response::json(&json!({ "linked": simkl::token(user).is_some() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_when_unset() {
        assert_eq!(status("u", &Settings::default()).status, 503);
    }

    #[test]
    fn the_poll_is_pending_until_simkl_answers_ok() {
        assert_eq!(approved(br#"{"result":"KO"}"#).unwrap(), None);
        assert_eq!(approved(br#"{"result":"OK","access_token":"t"}"#).unwrap(), Some("t".into()));
    }
}
