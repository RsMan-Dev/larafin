//! The listens that did not reach ListenBrainz, kept per user as one key each, and sent again in batches by the `flush` task.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::LogLevel;
#[cfg(not(test))]
use larafin_sdk::host;
use serde::de::DeserializeOwned;

use crate::api::{self, Failure};
use crate::link::{self, Link};
use crate::listen::{self, Listen};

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

fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn forget(user: &str) {
    host::delete(&legacy(user));
    keys(user).iter().for_each(|key| host::delete(key));
}

/// Keeps a listen ListenBrainz did not take; at most `LIMIT` are kept, the newest.
pub fn push(user: &str, listen: Listen) {
    host::set(&entry_key(user, now_ms()), &serde_json::to_vec(&listen).unwrap_or_default());
    let keys = keys(user);
    keys[..keys.len().saturating_sub(LIMIT)].iter().for_each(|key| host::delete(key));
}

/// Turns the single-key list into one key per listen, in its order, then drops the list.
fn migrate(user: &str) {
    let Some(old) = host::get(&legacy(user)) else { return };
    let list: Vec<Listen> = serde_json::from_slice(&old).unwrap_or_default();
    let base = now_ms();
    for (i, listen) in list.iter().enumerate() {
        host::set(&entry_key(user, base + i as u64), &serde_json::to_vec(listen).unwrap_or_default());
    }
    host::delete(&legacy(user));
}

/// Sends the queue oldest first in batches of `BATCH`; a batch's keys go once `send` accepts it. An error stops, keeping the rest.
fn send_batches<E>(user: &str, mut send: impl FnMut(&[Listen]) -> Result<(), E>) -> Result<(), E> {
    migrate(user);
    for chunk in keys(user).chunks(BATCH) {
        let batch: Vec<Listen> = chunk.iter().filter_map(|key| load(key)).collect();
        if !batch.is_empty() {
            send(&batch)?;
        }
        chunk.iter().for_each(|key| host::delete(key));
    }
    Ok(())
}

/// Sends a user's queue, oldest first. A retry or a revoked token keeps the rest queued; a refusal drops its batch.
fn flush(link: &Link, user: &str) -> Result<(), Failure> {
    send_batches(user, |batch| {
        let payload = batch.iter().map(|l| listen::entry(l, true)).collect();
        match api::submit(&link.token, "import", payload) {
            Ok(()) => Ok(()),
            Err(stop @ (Failure::Retry(_) | Failure::Revoked)) => Err(stop),
            Err(refused) => {
                host::log(LogLevel::Warn, &format!("listens batch dropped: {refused}"));
                Ok(())
            }
        }
    })
}

/// The `flush` task: every linked user's queue.
pub fn run() -> Result<(), String> {
    for user in link::users() {
        let Some(link) = link::link(&user) else { continue };
        if let Err(e) = flush(&link, &user) {
            link::failed(&user, "flush", e);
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
        static KV: RefCell<BTreeMap<String, Vec<u8>>> = RefCell::new(BTreeMap::new());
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
    use serde_json::json;

    use super::*;

    fn listen(at: u64) -> Listen {
        Listen { artist: "A".into(), track: "T".into(), release: None, info: json!({}), listened_at: at }
    }

    #[test]
    fn two_pushes_keep_two_keys() {
        push("u", listen(1));
        push("u", listen(2));
        assert_eq!(host::keys("queue:u:").len(), 2);
    }

    #[test]
    fn the_queue_keeps_the_newest_500() {
        (0..LIMIT as u64 + 2).for_each(|t| push("u", listen(t)));
        assert_eq!(keys("u").len(), LIMIT);
    }

    #[test]
    fn a_temporary_failure_keeps_its_batch_and_the_rest() {
        (0..BATCH as u64 + 20).for_each(|t| push("p", listen(t)));
        let mut sent = 0;
        let result = send_batches("p", |batch| {
            sent += batch.len();
            if sent > BATCH { Err("down") } else { Ok(()) }
        });
        assert_eq!(result, Err("down"));
        assert_eq!(keys("p").len(), 20);
        assert!(send_batches::<()>("p", |_| Ok(())).is_ok());
        assert!(keys("p").is_empty());
    }

    #[test]
    fn the_old_single_key_list_becomes_one_key_per_listen() {
        host::set("queue:m", &serde_json::to_vec(&[listen(1), listen(2)]).unwrap());
        let mut order = Vec::new();
        send_batches::<()>("m", |batch| {
            order.extend(batch.iter().map(|l| l.listened_at));
            Ok(())
        })
        .unwrap();
        assert_eq!(order, vec![1, 2]);
        assert!(host::get("queue:m").is_none());
    }
}
