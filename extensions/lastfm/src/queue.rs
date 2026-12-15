//! The scrobbles that did not reach Last.fm, kept per user, and sent again in batches by the `flush` task.

use larafin_sdk::{LogLevel, host};

use crate::api::{self, Failure, Settings};
use crate::link;
use crate::scrobble::{self, Scrobble};

const LIMIT: usize = 500;
const BATCH: usize = 50;

fn key(user: &str) -> String {
    format!("queue:{user}")
}

fn load(user: &str) -> Vec<Scrobble> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store(user: &str, list: &[Scrobble]) {
    if list.is_empty() {
        host::delete(&key(user));
    } else {
        host::set(&key(user), &serde_json::to_vec(list).unwrap_or_default());
    }
}

pub fn forget(user: &str) {
    host::delete(&key(user));
}

/// Keeps at most `LIMIT` scrobbles, the newest.
fn trim(list: &mut Vec<Scrobble>) {
    let excess = list.len().saturating_sub(LIMIT);
    list.drain(..excess);
}

pub fn push(user: &str, scrobble: Scrobble) {
    let mut list = load(user);
    list.push(scrobble);
    trim(&mut list);
    store(user, &list);
}

/// The next batch to send: the oldest `BATCH` scrobbles.
fn next_batch(list: &[Scrobble]) -> &[Scrobble] {
    &list[..list.len().min(BATCH)]
}

/// Sends a user's queue, oldest first. A network failure keeps the rest queued; a refusal by Last.fm drops its batch.
fn flush(settings: &Settings, user: &str, session: &str) -> Result<(), String> {
    let mut list = load(user);
    while !list.is_empty() {
        let batch = next_batch(&list).to_vec();
        match api::call(settings, "track.scrobble", scrobble::params(&batch), Some(session)) {
            Ok(_) => {}
            Err(Failure::Unreachable(e)) => return Err(e),
            Err(refused) => host::log(LogLevel::Warn, &format!("scrobble batch dropped: {refused}")),
        }
        list.drain(..batch.len());
        store(user, &list);
    }
    Ok(())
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
mod tests {
    use super::*;

    fn scrobble(timestamp: u64) -> Scrobble {
        Scrobble { artist: "A".into(), track: "T".into(), album: None, timestamp }
    }

    #[test]
    fn batches_hold_fifty_scrobbles_oldest_first() {
        let list: Vec<Scrobble> = (0..120).map(scrobble).collect();
        assert_eq!(next_batch(&list).len(), 50);
        assert_eq!(next_batch(&list[100..]).len(), 20);
        assert_eq!(next_batch(&list)[49].timestamp, 49);
        assert!(next_batch(&[]).is_empty());
    }

    #[test]
    fn the_queue_keeps_the_newest_500() {
        let mut list: Vec<Scrobble> = (0..510).map(scrobble).collect();
        trim(&mut list);
        assert_eq!(list.len(), 500);
        assert_eq!(list[0].timestamp, 10);
    }
}
