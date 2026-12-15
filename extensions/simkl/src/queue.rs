//! The marks Simkl did not take, kept per user, and sent again in one request by the hourly `flush` task.

use larafin_sdk::{LogLevel, host};
use serde_json::{Map, Value};

use crate::simkl::{self, Outcome, Settings};

const LIMIT: usize = 500;

fn key(user: &str) -> String {
    format!("queue:{user}")
}

fn load(user: &str) -> Vec<Value> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store(user: &str, list: &[Value]) {
    if list.is_empty() {
        host::delete(&key(user));
    } else {
        host::set(&key(user), &serde_json::to_vec(list).unwrap_or_default());
    }
}

pub fn forget(user: &str) {
    host::delete(&key(user));
}

/// Keeps a body Simkl did not take; at most `LIMIT` are kept, the newest.
pub fn push(user: &str, body: Value) {
    let mut list = load(user);
    list.push(body);
    let excess = list.len().saturating_sub(LIMIT);
    list.drain(..excess);
    store(user, &list);
}

/// The queued bodies as one: their movies, then their shows, in order.
fn merged(bodies: &[Value]) -> Value {
    let mut movies = Vec::new();
    let mut shows = Vec::new();
    for body in bodies {
        movies.extend(body["movies"].as_array().into_iter().flatten().cloned());
        shows.extend(body["shows"].as_array().into_iter().flatten().cloned());
    }
    let mut all = Map::new();
    if !movies.is_empty() {
        all.insert("movies".into(), movies.into());
    }
    if !shows.is_empty() {
        all.insert("shows".into(), shows.into());
    }
    Value::Object(all)
}

/// Sends a user's queue in one request. A network failure or a 5xx keeps it queued; a refusal drops it.
fn flush(settings: &Settings, user: &str) -> Result<(), String> {
    let list = load(user);
    let Some(token) = simkl::token(user).filter(|_| !list.is_empty()) else { return Ok(()) };
    match simkl::send_history(settings, &token, &merged(&list)) {
        Outcome::Sent => {}
        Outcome::Retry(e) => return Err(e),
        Outcome::Refused(status) => host::log(LogLevel::Warn, &format!("marks dropped: Simkl HTTP {status}")),
    }
    host::delete(&key(user));
    Ok(())
}

/// The `flush` task: every linked user's queue.
pub fn run(settings: &Settings) -> Result<(), String> {
    for user in simkl::linked_users() {
        if let Err(e) = flush(settings, &user) {
            host::log(LogLevel::Warn, &format!("flush: {e}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn queued_marks_go_in_one_body() {
        let bodies = [
            json!({ "movies": [{ "ids": { "imdb": "tt1" }, "watched_at": "t" }] }),
            json!({ "shows": [{ "ids": { "tvdb": 7 }, "seasons": [] }] }),
            json!({ "movies": [{ "ids": { "tmdb": 2 }, "watched_at": "t" }] }),
        ];
        assert_eq!(
            merged(&bodies),
            json!({ "movies": [{ "ids": { "imdb": "tt1" }, "watched_at": "t" }, { "ids": { "tmdb": 2 }, "watched_at": "t" }], "shows": [{ "ids": { "tvdb": 7 }, "seasons": [] }] })
        );
        assert_eq!(merged(&[]), json!({}));
    }
}
