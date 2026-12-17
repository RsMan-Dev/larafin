//! The marks Simkl did not take, kept per user as one key each, and sent again in batches by the hourly `flush` task.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::LogLevel;
#[cfg(not(test))]
use larafin_sdk::host;
use serde_json::{Map, Value};

use crate::simkl::{self, Outcome, Settings};

const LIMIT: usize = 500;
const BATCH: usize = 100;

fn prefix(user: &str) -> String {
    format!("queue:{user}:")
}

/// The single-key list of earlier versions, moved into `prefix` keys by the first flush.
fn legacy(user: &str) -> String {
    format!("queue:{user}")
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
    host::delete(&legacy(user));
    keys(user).iter().for_each(|key| host::delete(key));
}

/// Keeps a body Simkl did not take; at most `LIMIT` are kept, the newest.
pub fn push(user: &str, body: Value) {
    host::set(&entry_key(user, now_ms()), &serde_json::to_vec(&body).unwrap_or_default());
    let keys = keys(user);
    keys[..keys.len().saturating_sub(LIMIT)].iter().for_each(|key| host::delete(key));
}

/// Turns the single-key list into one key per body, in its order, then drops the list.
fn migrate(user: &str) {
    let Some(old) = host::get(&legacy(user)) else { return };
    let list: Vec<Value> = serde_json::from_slice(&old).unwrap_or_default();
    let base = now_ms();
    for (i, body) in list.iter().enumerate() {
        host::set(&entry_key(user, base + i as u64), &serde_json::to_vec(body).unwrap_or_default());
    }
    host::delete(&legacy(user));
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

/// Sends the queue oldest first in batches of `BATCH`, each with its key; a batch's keys go once `send` accepts it. An error stops, keeping the rest.
fn send_batches<E>(user: &str, mut send: impl FnMut(&[(String, Value)]) -> Result<(), E>) -> Result<(), E> {
    migrate(user);
    for chunk in keys(user).chunks(BATCH) {
        let entries: Vec<(String, Value)> = chunk.iter().filter_map(|key| load(key).map(|body| (key.clone(), body))).collect();
        if !entries.is_empty() {
            send(&entries)?;
        }
        chunk.iter().for_each(|key| host::delete(key));
    }
    Ok(())
}

/// After a 422 on a whole batch, sends its bodies one by one: the refused ones are dropped, a failure keeps the rest queued.
fn one_by_one(entries: &[(String, Value)], send: impl Fn(&Value) -> Outcome) -> Result<(), String> {
    for (key, body) in entries {
        match send(body) {
            Outcome::Sent => {}
            Outcome::Retry(e) => return Err(e),
            Outcome::Refused(status) => host::log(LogLevel::Warn, &format!("mark dropped: Simkl HTTP {status}")),
            Outcome::Missing(titles) => host::log(LogLevel::Warn, &format!("mark not found on Simkl: {titles}")),
        }
        host::delete(key);
    }
    Ok(())
}

/// Sends a user's queue in batches. A network failure or a 5xx keeps the rest queued; a refusal drops its batch, or only its refused bodies after a 422.
fn flush(settings: &Settings, user: &str) -> Result<(), String> {
    let Some(token) = simkl::token(user) else { return Ok(()) };
    send_batches(user, |entries| {
        let bodies: Vec<Value> = entries.iter().map(|(_, body)| body.clone()).collect();
        match simkl::send_history(settings, &token, &merged(&bodies)) {
            Outcome::Sent => Ok(()),
            Outcome::Retry(e) => Err(e),
            Outcome::Refused(422) if entries.len() > 1 => one_by_one(entries, |body| simkl::send_history(settings, &token, body)),
            Outcome::Refused(status) => {
                host::log(LogLevel::Warn, &format!("marks dropped: Simkl HTTP {status}"));
                Ok(())
            }
            Outcome::Missing(titles) => {
                host::log(LogLevel::Warn, &format!("marks not found on Simkl: {titles}"));
                Ok(())
            }
        }
    })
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

    #[test]
    fn two_pushes_keep_two_keys() {
        push("u", json!({ "shows": [] }));
        push("u", json!({ "shows": [] }));
        let keys = host::keys("queue:u:");
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|k| k.len() > "queue:u:".len() + 13));
    }

    #[test]
    fn the_queue_keeps_the_newest_500() {
        (0..LIMIT + 2).for_each(|i| push("u", json!({ "shows": [{ "n": i }] })));
        assert_eq!(keys("u").len(), LIMIT);
    }

    #[test]
    fn a_temporary_failure_keeps_its_batch_and_the_rest() {
        (0..BATCH + 50).for_each(|i| push("p", json!({ "shows": [{ "n": i }] })));
        let mut sent = 0;
        let result = send_batches("p", |bodies| {
            sent += bodies.len();
            if sent > BATCH { Err("down") } else { Ok(()) }
        });
        assert_eq!(result, Err("down"));
        assert_eq!(keys("p").len(), 50);
        assert!(send_batches::<()>("p", |_| Ok(())).is_ok());
        assert!(keys("p").is_empty());
    }

    #[test]
    fn after_a_422_a_refusal_drops_its_body_and_a_failure_keeps_the_rest() {
        let entries: Vec<(String, Value)> = (1..=3).map(|i| (format!("queue:o:{i}"), json!({ "shows": [{ "n": i }] }))).collect();
        entries.iter().for_each(|(key, body)| host::set(key, &serde_json::to_vec(body).unwrap()));
        let calls = std::cell::Cell::new(0);
        let result = one_by_one(&entries, |_| {
            calls.set(calls.get() + 1);
            match calls.get() {
                1 => Outcome::Sent,
                2 => Outcome::Refused(422),
                _ => Outcome::Retry("down".into()),
            }
        });
        assert_eq!(result, Err("down".to_string()));
        assert_eq!(host::keys("queue:o:"), ["queue:o:3"]);
    }

    #[test]
    fn the_old_single_key_list_becomes_one_key_per_body() {
        let old = json!([{ "shows": [{ "n": 1 }] }, { "shows": [{ "n": 2 }] }]);
        host::set("queue:m", &serde_json::to_vec(&old).unwrap());
        let mut order = Vec::new();
        send_batches::<()>("m", |bodies| {
            order.extend(bodies.iter().map(|(_, body)| body.clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(order, vec![json!({ "shows": [{ "n": 1 }] }), json!({ "shows": [{ "n": 2 }] })]);
        assert!(host::get("queue:m").is_none());
    }
}
