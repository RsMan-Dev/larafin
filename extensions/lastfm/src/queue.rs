//! The scrobbles that did not reach Last.fm, kept per user as one key each, and sent again in batches by the `flush` task.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::LogLevel;
#[cfg(not(test))]
use larafin_sdk::host;
use serde::de::DeserializeOwned;

use crate::api::{self, Failure, Settings};
use crate::link;
use crate::scrobble::{self, Scrobble};

const LIMIT: usize = 500;
const BATCH: usize = 50;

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

/// Keeps a scrobble Last.fm did not take; at most `LIMIT` are kept, the newest.
pub fn push(user: &str, scrobble: Scrobble) {
    host::set(&entry_key(user, now_ms()), &serde_json::to_vec(&scrobble).unwrap_or_default());
    let keys = keys(user);
    keys[..keys.len().saturating_sub(LIMIT)].iter().for_each(|key| host::delete(key));
}

/// Turns the single-key list into one key per scrobble, in its order, then drops the list.
fn migrate(user: &str) {
    let Some(old) = host::get(&legacy(user)) else { return };
    let list: Vec<Scrobble> = serde_json::from_slice(&old).unwrap_or_default();
    let base = now_ms();
    for (i, scrobble) in list.iter().enumerate() {
        host::set(&entry_key(user, base + i as u64), &serde_json::to_vec(scrobble).unwrap_or_default());
    }
    host::delete(&legacy(user));
}

/// Sends the queue oldest first in batches of `BATCH`, each scrobble with its key; a batch's keys go once `send` accepts it. An error stops, keeping the rest.
fn send_batches<E>(user: &str, mut send: impl FnMut(&[(String, Scrobble)]) -> Result<(), E>) -> Result<(), E> {
    migrate(user);
    for chunk in keys(user).chunks(BATCH) {
        let batch: Vec<(String, Scrobble)> = chunk.iter().filter_map(|key| load(key).map(|s| (key.clone(), s))).collect();
        if !batch.is_empty() {
            send(&batch)?;
        }
        chunk.iter().for_each(|key| host::delete(key));
    }
    Ok(())
}

/// After a refusal of a whole batch, sends its scrobbles one by one: the refused ones are dropped, a failure keeps the rest queued.
fn one_by_one(entries: &[(String, Scrobble)], send: impl Fn(&Scrobble) -> Result<(), Failure>) -> Result<(), Failure> {
    for (key, scrobble) in entries {
        match send(scrobble) {
            Ok(()) => {}
            Err(stop @ (Failure::Unreachable(_) | Failure::Revoked(_))) => return Err(stop),
            Err(refused) => host::log(LogLevel::Warn, &format!("scrobble dropped: {refused}")),
        }
        host::delete(key);
    }
    Ok(())
}

/// Sends a user's queue, oldest first. A network failure keeps the rest queued; a revoked session unlinks the account;
/// a refusal by Last.fm drops its batch, or only its refused scrobbles when the batch has more than one.
fn flush(settings: &Settings, user: &str, session: &str) -> Result<(), String> {
    let send = |batch: &[Scrobble]| api::call(settings, "track.scrobble", scrobble::params(batch), Some(session)).map(|answer| scrobble::log_ignored(&answer));
    send_batches(user, |entries| {
        let batch: Vec<Scrobble> = entries.iter().map(|(_, s)| s.clone()).collect();
        match send(&batch) {
            Ok(()) => Ok(()),
            Err(Failure::Unreachable(e)) => Err(e),
            Err(revoked @ Failure::Revoked(_)) => Err(link::failed(user, "flush", revoked)),
            Err(Failure::Refused(_)) if entries.len() > 1 => one_by_one(entries, |s| send(std::slice::from_ref(s))).map_err(|f| link::failed(user, "flush", f)),
            Err(refused) => {
                host::log(LogLevel::Warn, &format!("scrobble batch dropped: {refused}"));
                Ok(())
            }
        }
    })
}

/// The `flush` task: every linked user's queue.
pub fn run(settings: &Settings) -> Result<(), String> {
    for user in link::users() {
        let Some(link) = link::link(&user) else { continue };
        if let Err(e) = flush(settings, &user, &link.key) {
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

    fn scrobble(timestamp: u64) -> Scrobble {
        Scrobble { artist: "A".into(), track: "T".into(), album: None, timestamp }
    }

    #[test]
    fn two_pushes_keep_two_keys() {
        push("u", scrobble(1));
        push("u", scrobble(2));
        assert_eq!(host::keys("queue:u:").len(), 2);
    }

    #[test]
    fn the_queue_keeps_the_newest_500() {
        (0..LIMIT as u64 + 2).for_each(|t| push("u", scrobble(t)));
        assert_eq!(keys("u").len(), LIMIT);
    }

    #[test]
    fn a_temporary_failure_keeps_its_batch_and_the_rest() {
        (0..BATCH as u64 + 20).for_each(|t| push("p", scrobble(t)));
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
    fn after_a_refusal_a_scrobble_drops_and_a_failure_keeps_the_rest() {
        let entries: Vec<(String, Scrobble)> = (1..=3u64).map(|t| (format!("queue:o:{t}"), scrobble(t))).collect();
        entries.iter().for_each(|(key, s)| host::set(key, &serde_json::to_vec(s).unwrap()));
        let calls = std::cell::Cell::new(0);
        let result = one_by_one(&entries, |_| {
            calls.set(calls.get() + 1);
            match calls.get() {
                1 => Ok(()),
                2 => Err(Failure::Refused("ignored".into())),
                _ => Err(Failure::Unreachable("down".into())),
            }
        });
        assert!(matches!(result, Err(Failure::Unreachable(_))));
        assert_eq!(host::keys("queue:o:"), ["queue:o:3"]);
    }

    #[test]
    fn the_old_single_key_list_becomes_one_key_per_scrobble() {
        host::set("queue:m", &serde_json::to_vec(&[scrobble(1), scrobble(2)]).unwrap());
        let mut order = Vec::new();
        send_batches::<()>("m", |batch| {
            order.extend(batch.iter().map(|(_, s)| s.timestamp));
            Ok(())
        })
        .unwrap();
        assert_eq!(order, vec![1, 2]);
        assert!(host::get("queue:m").is_none());
    }
}
