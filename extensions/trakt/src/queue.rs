//! The stops Trakt did not take, kept per user as one key each, and sent again by the hourly `flush` task.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::LogLevel;
#[cfg(not(test))]
use larafin_sdk::host;
use serde_json::{Map, Value, json};

use crate::trakt::{self, Settings, now};

const LIMIT: usize = 500;
const BATCH: usize = 100;

fn prefix(user: &str) -> String {
    format!("queue:{user}:")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn entry_key(user: &str, ms: u64) -> String {
    format!("{}{ms:013}:{:016x}", prefix(user), RandomState::new().build_hasher().finish())
}

/// The user's keys, oldest first: the zero-padded milliseconds sort them.
fn keys(user: &str) -> Vec<String> {
    let mut keys = host::keys(&prefix(user));
    keys.sort();
    keys
}

fn load(key: &str) -> Option<Value> {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn forget(user: &str) {
    keys(user).iter().for_each(|key| host::delete(key));
}

/// Keeps a stop Trakt did not take, stamped with the time it stopped; at most `LIMIT` are kept, the newest.
pub fn push(user: &str, mut stop: Value) {
    stop["watched_at"] = json!(iso(now()));
    host::set(&entry_key(user, now_ms()), &serde_json::to_vec(&stop).unwrap_or_default());
    let keys = keys(user);
    keys[..keys.len().saturating_sub(LIMIT)].iter().for_each(|key| host::delete(key));
}

/// What became of a stop: kept for a later send, or refused for good.
pub enum Outcome {
    Sent,
    Retry(String),
    Refused(u16),
}

/// The outcome of a status, or of no answer: a rate limit, a 5xx or a failed call is sent again; any other refusal is final.
pub fn judge(answer: Result<u16, String>) -> Outcome {
    match answer {
        Ok(status) if (200..300).contains(&status) => Outcome::Sent,
        Ok(status) if status == 429 || status >= 500 => Outcome::Retry(format!("Trakt HTTP {status}")),
        Ok(status) => Outcome::Refused(status),
        Err(e) => Outcome::Retry(e),
    }
}

/// Posts a scrobble `action` (`start` or `stop`) with the user's token.
pub fn send(settings: &Settings, token: &str, action: &str, body: &Value) -> Outcome {
    judge(trakt::call(settings, "POST", &format!("/scrobble/{action}"), Some(token), Some(body)).map(|a| a.status))
}

/// The `/sync/history` body of queued stops: movies and episodes apart, each at the time it stopped.
fn history(stops: &[Value]) -> Value {
    let (mut movies, mut shows) = (Vec::new(), Vec::new());
    for stop in stops {
        let at = &stop["watched_at"];
        if let Some(movie) = stop.get("movie") {
            movies.push(json!({ "ids": movie["ids"], "watched_at": at }));
        } else if let Some(show) = stop.get("show") {
            let episode = &stop["episode"];
            shows.push(json!({ "ids": show["ids"], "seasons": [{ "number": episode["season"], "episodes": [{ "number": episode["number"], "watched_at": at }] }] }));
        }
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

/// Sends the queued stops oldest first, in batches of `BATCH` to `/sync/history`; a retry keeps the rest, a refusal drops its batch.
fn flush(settings: &Settings, user: &str) -> Result<(), String> {
    let keys = keys(user);
    if keys.is_empty() {
        return Ok(());
    }
    let Some(token) = trakt::access(settings, user)? else { return Ok(()) };
    for chunk in keys.chunks(BATCH) {
        let stops: Vec<Value> = chunk.iter().filter_map(|key| load(key)).collect();
        if !stops.is_empty() {
            let body = history(&stops);
            match judge(trakt::call(settings, "POST", "/sync/history", Some(&token), Some(&body)).map(|a| a.status)) {
                Outcome::Sent => {}
                Outcome::Retry(e) => return Err(e),
                Outcome::Refused(status) => host::log(LogLevel::Warn, &format!("stops dropped: Trakt HTTP {status}")),
            }
        }
        chunk.iter().for_each(|key| host::delete(key));
    }
    Ok(())
}

/// The `flush` task: every linked user's queue.
pub fn run(settings: &Settings) -> Result<(), String> {
    for user in trakt::linked_users() {
        if let Err(e) = flush(settings, &user) {
            host::log(LogLevel::Warn, &format!("flush: {e}"));
        }
    }
    Ok(())
}

/// `yyyy-mm-ddThh:mm:ssZ` of a Unix time, in UTC.
fn iso(secs: u64) -> String {
    let day = secs % 86_400;
    format!("{}T{:02}:{:02}:{:02}Z", ymd(secs), day / 3600, day % 3600 / 60, day % 60)
}

/// `yyyy-mm-dd` of a Unix time, in UTC.
fn ymd(secs: u64) -> String {
    let z = secs / 86_400 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod host {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use larafin_sdk::LogLevel;

    thread_local! {
        static KV: RefCell<BTreeMap<String, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn get(key: &str) -> Option<Vec<u8>> {
        KV.with_borrow(|kv| kv.get(key).cloned())
    }

    pub fn set(key: &str, value: &[u8]) {
        KV.with_borrow_mut(|kv| {
            kv.insert(key.into(), value.to_vec());
        });
    }

    pub fn delete(key: &str) {
        KV.with_borrow_mut(|kv| {
            kv.remove(key);
        });
    }

    pub fn keys(prefix: &str) -> Vec<String> {
        KV.with_borrow(|kv| kv.keys().filter(|k| k.starts_with(prefix)).cloned().collect())
    }

    pub fn log(_: LogLevel, _: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_stops_go_to_history_movies_and_episodes_apart_at_their_own_time() {
        let movie = json!({ "movie": { "ids": { "imdb": "tt1" } }, "progress": 95.0, "watched_at": "2026-12-16T10:00:00Z" });
        let episode = json!({ "show": { "ids": { "tvdb": 7 } }, "episode": { "season": 2, "number": 5 }, "progress": 99.0, "watched_at": "2026-12-16T11:00:00Z" });
        assert_eq!(
            history(&[movie, episode]),
            json!({ "movies": [{ "ids": { "imdb": "tt1" }, "watched_at": "2026-12-16T10:00:00Z" }], "shows": [{ "ids": { "tvdb": 7 }, "seasons": [{ "number": 2, "episodes": [{ "number": 5, "watched_at": "2026-12-16T11:00:00Z" }] }] }] })
        );
        assert_eq!(history(&[]), json!({}));
    }

    #[test]
    fn times_are_iso_8601_in_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(951_782_400 + 3723), "2000-02-29T01:02:03Z");
    }

    #[test]
    fn a_stop_is_kept_on_a_retry_and_dropped_on_a_refusal() {
        assert!(matches!(judge(Ok(201)), Outcome::Sent));
        assert!(matches!(judge(Ok(429)), Outcome::Retry(_)));
        assert!(matches!(judge(Ok(503)), Outcome::Retry(_)));
        assert!(matches!(judge(Err("network".into())), Outcome::Retry(_)));
        assert!(matches!(judge(Ok(409)), Outcome::Refused(409)));
        assert!(matches!(judge(Ok(401)), Outcome::Refused(401)));
    }

    #[test]
    fn the_queue_keeps_the_newest() {
        (0..LIMIT + 2).for_each(|i| push("u", json!({ "n": i })));
        assert_eq!(keys("u").len(), LIMIT);
    }
}
