//! The lists of each user, and the playlist each list fills, in the extension's store.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::host;

use crate::rules::Def;

fn key(user: &str, id: &str) -> String {
    format!("def:{user}:{id}")
}

fn read(key: &str) -> Option<Def> {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn get(user: &str, id: &str) -> Option<Def> {
    read(&key(user, id))
}

/// The lists of one user, as stored.
pub fn of(user: &str) -> Vec<Def> {
    host::values(&format!("def:{user}:")).iter().filter_map(|(_, b)| serde_json::from_slice(b).ok()).collect()
}

/// Every list, with its user's id.
pub fn all() -> Vec<(String, Def)> {
    host::values("def:")
        .into_iter()
        .filter_map(|(k, b)| {
            let (user, _) = k.strip_prefix("def:")?.split_once(':')?;
            Some((user.to_owned(), serde_json::from_slice(&b).ok()?))
        })
        .collect()
}

pub fn save(user: &str, def: &Def) {
    host::set(&key(user, &def.id), &serde_json::to_vec(def).unwrap_or_default());
}

/// Forgets the list; its playlist stays, as the user left it.
pub fn delete(user: &str, id: &str) {
    host::delete(&key(user, id));
    host::delete(&playlist_key(user, id));
}

pub fn new_id() -> String {
    format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

fn playlist_key(user: &str, id: &str) -> String {
    format!("playlist:{user}:{id}")
}

pub fn playlist(user: &str, id: &str) -> Option<String> {
    host::get(&playlist_key(user, id)).and_then(|b| String::from_utf8(b).ok())
}

pub fn set_playlist(user: &str, id: &str, playlist: &str) {
    host::set(&playlist_key(user, id), playlist.as_bytes());
}
