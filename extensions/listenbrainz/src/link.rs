//! The user's link to ListenBrainz: the token pasted in the preferences, checked once and kept under the user.

use larafin_sdk::{LogLevel, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::{self, Failure};
use crate::{listen, queue};

#[derive(Serialize, Deserialize, Clone)]
pub struct Link {
    pub token: String,
    pub user_name: String,
}

#[derive(Deserialize)]
pub struct Token {
    token: String,
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

pub fn link(user: &str) -> Option<Link> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok())
}

/// The users who linked an account, by id.
pub fn users() -> Vec<String> {
    host::keys("user:").into_iter().filter_map(|k| k.strip_prefix("user:").map(str::to_owned)).collect()
}

/// The token is checked with ListenBrainz before it is kept; one it does not know is refused.
pub fn start(user: &str, answer: Token) -> Response {
    match api::validate(&answer.token) {
        Ok(Some(user_name)) => {
            let link = Link { token: answer.token, user_name: user_name.clone() };
            host::set(&key(user), &serde_json::to_vec(&link).unwrap_or_default());
            Response::json(&json!({ "linked": true, "name": user_name }))
        }
        Ok(None) | Err(Failure::Revoked) => Response::text(400, "ListenBrainz does not know this token"),
        Err(failure) => {
            failed(user, "validate", failure);
            Response::text(502, "ListenBrainz did not answer")
        }
    }
}

/// Forgets the account here; the queue and the playing track go with it, since they belong to that account.
pub fn forget(user: &str) {
    host::delete(&key(user));
    queue::forget(user);
    listen::forget_playing(user);
}

/// A token ListenBrainz no longer takes unlinks the account; any other failure is logged, never with the token.
pub fn failed(user: &str, what: &str, failure: Failure) {
    if let Failure::Revoked = failure {
        forget(user);
        host::log(LogLevel::Warn, &format!("{what}: token revoked, account of {user} unlinked"));
    } else {
        host::log(LogLevel::Warn, &format!("{what}: {failure}"));
    }
}

pub fn status(user: &str) -> Response {
    let name = link(user).map(|l| l.user_name);
    Response::json(&json!({ "linked": name.is_some(), "name": name }))
}
