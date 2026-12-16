//! The signed-in user's link to Trakt, by Trakt's device code: the code is kept here, never sent to the browser.

use larafin_sdk::{LogLevel, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::queue;
use crate::trakt::{self, Grant, Settings, Tokens, now};

#[derive(Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    device_code: String,
    expires_at: u64,
}

fn pending_key(user: &str) -> String {
    format!("pending:{user}")
}

fn pending(user: &str) -> Option<Pending> {
    host::get(&pending_key(user)).and_then(|b| serde_json::from_slice(&b).ok())
}

/// Asks Trakt for a code the user enters on its site; the answer is the code to show and how often to poll.
pub fn start(settings: &Settings, user: &str) -> Result<Response, String> {
    let body = json!({ "client_id": settings.client_id });
    let answer = trakt::call(settings, "POST", "/oauth/device/code", None, Some(&body))?;
    if trakt::key_refused(answer.status) {
        return Ok(Response::text(400, "Trakt does not take this client ID"));
    }
    let device: Device = trakt::read(answer)?;
    let waiting = Pending { device_code: device.device_code, expires_at: now() + device.expires_in };
    host::set(&pending_key(user), &serde_json::to_vec(&waiting).map_err(|e| e.to_string())?);
    Ok(Response::json(&json!({ "user_code": device.user_code, "verification_url": device.verification_url, "interval": device.interval })))
}

/// Whether the user entered the code: `pending` until then. Trakt's refusals end the attempt.
pub fn poll(settings: &Settings, user: &str) -> Result<Response, String> {
    let Some(waiting) = pending(user) else { return Ok(Response::text(404, "no link in progress")) };
    if waiting.expires_at <= now() {
        host::delete(&pending_key(user));
        return Ok(Response::text(410, "the code expired"));
    }
    let body = json!({ "code": waiting.device_code, "client_id": settings.client_id, "client_secret": settings.client_secret });
    let answer = trakt::call(settings, "POST", "/oauth/device/token", None, Some(&body))?;
    match answer.status {
        200 => {
            let grant: Grant = trakt::read(answer)?;
            trakt::save(user, &Tokens::from_grant(grant));
            host::delete(&pending_key(user));
            Ok(Response::json(&json!({ "pending": false })))
        }
        400 => Ok(Response::json(&json!({ "pending": true }))),
        429 => Ok(Response::json(&json!({ "pending": true, "slow_down": true }))),
        status => {
            host::delete(&pending_key(user));
            let code = if trakt::key_refused(status) { 400 } else if status >= 500 { 502 } else { 403 };
            Ok(Response::text(code, &format!("Trakt HTTP {status}")))
        }
    }
}

/// Revokes the user's token at Trakt, then forgets it here whatever Trakt answers; a failure is logged without the token.
pub fn unlink(settings: &Settings, user: &str) -> Response {
    if let Some(tokens) = trakt::tokens(user) {
        let body = json!({ "token": tokens.access_token, "client_id": settings.client_id, "client_secret": settings.client_secret });
        match trakt::call(settings, "POST", "/oauth/revoke", None, Some(&body)) {
            Ok(answer) if (200..300).contains(&answer.status) => {}
            Ok(answer) => host::log(LogLevel::Warn, &format!("revoke: Trakt HTTP {}", answer.status)),
            Err(e) => host::log(LogLevel::Warn, &format!("revoke: {e}")),
        }
    }
    trakt::forget(user);
    queue::forget(user);
    host::delete(&pending_key(user));
    Response::json(&json!({ "linked": false }))
}

pub fn status(user: &str, settings: &Settings) -> Response {
    if !settings.configured() {
        return Response::text(503, "Trakt is not set up");
    }
    Response::json(&json!({ "linked": trakt::tokens(user).is_some() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_when_unset() {
        assert_eq!(status("u", &Settings::default()).status, 503);
    }
}
