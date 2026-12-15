//! The listens that did not reach ListenBrainz, kept per user, and sent again in batches by the `flush` task.

use larafin_sdk::{LogLevel, host};

use crate::api::{self, Failure};
use crate::link::{self, Link};
use crate::listen::{self, Listen};

const LIMIT: usize = 500;
const BATCH: usize = 100;

fn key(user: &str) -> String {
    format!("queue:{user}")
}

fn load(user: &str) -> Vec<Listen> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store(user: &str, list: &[Listen]) {
    if list.is_empty() {
        host::delete(&key(user));
    } else {
        host::set(&key(user), &serde_json::to_vec(list).unwrap_or_default());
    }
}

pub fn forget(user: &str) {
    host::delete(&key(user));
}

/// Keeps at most `LIMIT` listens, the newest.
fn trim(list: &mut Vec<Listen>) {
    let excess = list.len().saturating_sub(LIMIT);
    list.drain(..excess);
}

pub fn push(user: &str, listen: Listen) {
    let mut list = load(user);
    list.push(listen);
    trim(&mut list);
    store(user, &list);
}

/// The next batch to send: the oldest `BATCH` listens.
fn next_batch(list: &[Listen]) -> &[Listen] {
    &list[..list.len().min(BATCH)]
}

/// Sends a user's queue, oldest first. A retry or a revoked token keeps the rest queued; a refusal drops its batch.
fn flush(link: &Link, user: &str) -> Result<(), Failure> {
    let mut list = load(user);
    while !list.is_empty() {
        let batch = next_batch(&list).to_vec();
        let payload = batch.iter().map(|l| listen::entry(l, true)).collect();
        match api::submit(&link.token, "import", payload) {
            Ok(()) => {}
            Err(stop @ (Failure::Retry(_) | Failure::Revoked)) => return Err(stop),
            Err(refused) => host::log(LogLevel::Warn, &format!("listens batch dropped: {refused}")),
        }
        list.drain(..batch.len());
        store(user, &list);
    }
    Ok(())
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
mod tests {
    use serde_json::json;

    use super::*;

    fn listen(at: u64) -> Listen {
        Listen { artist: "A".into(), track: "T".into(), release: None, info: json!({}), listened_at: at }
    }

    #[test]
    fn batches_hold_a_hundred_listens_oldest_first() {
        let list: Vec<Listen> = (0..250).map(listen).collect();
        assert_eq!(next_batch(&list).len(), 100);
        assert_eq!(next_batch(&list[200..]).len(), 50);
        assert_eq!(next_batch(&list)[99].listened_at, 99);
        assert!(next_batch(&[]).is_empty());
    }

    #[test]
    fn the_queue_keeps_the_newest_500() {
        let mut list: Vec<Listen> = (0..510).map(listen).collect();
        trim(&mut list);
        assert_eq!(list.len(), 500);
        assert_eq!(list[0].listened_at, 10);
    }
}
