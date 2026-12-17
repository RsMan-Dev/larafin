//! Each user's notes, one key per title (`{user}:{id}`), and each item's total, in the extension's own store.

use larafin_sdk::host;
use serde::{Serialize, de::DeserializeOwned};

use crate::ratings::{Note, Notes, Total};

pub fn note(user: &str, id: &str) -> Result<Option<Note>, String> {
    load(&format!("{user}:{id}"))
}

pub fn save_note(user: &str, id: &str, note: &Note) -> Result<(), String> {
    save(&format!("{user}:{id}"), note)
}

pub fn delete_note(user: &str, id: &str) {
    host::delete(&format!("{user}:{id}"));
}

/// The notes of a user, read in one query.
pub fn notes(user: &str) -> Result<Notes, String> {
    let prefix = format!("{user}:");
    host::values(&prefix)
        .into_iter()
        .map(|(key, value)| Ok((key[prefix.len()..].to_owned(), serde_json::from_slice(&value).map_err(|e| e.to_string())?)))
        .collect()
}

pub fn count(user: &str) -> usize {
    host::keys(&format!("{user}:")).len()
}

/// Moves the notes of the former blob per user (`user:{user}`) to a key per title.
pub fn migrate(user: &str) -> Result<(), String> {
    let old = format!("user:{user}");
    let Some(bytes) = host::get(&old) else { return Ok(()) };
    let notes: Notes = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    for (id, note) in &notes {
        save_note(user, id, note)?;
    }
    host::delete(&old);
    Ok(())
}

pub fn total(id: &str) -> Result<Total, String> {
    Ok(load(&format!("item:{id}"))?.unwrap_or_default())
}

/// Changes the total of `id` under the host's lock, read then written, so two notes at once keep both.
pub fn change_total(id: &str, change: impl FnOnce(&mut Total)) -> Result<(), String> {
    let key = format!("rating:{id}");
    let Some(owner) = (0..3).find_map(|_| host::lock(&key, 10)) else { return Err("the ratings are busy, try again".into()) };
    let written = total(id).and_then(|mut t| {
        change(&mut t);
        save_total(id, &t)
    });
    host::unlock(&key, &owner);
    written
}

fn save_total(id: &str, total: &Total) -> Result<(), String> {
    let key = format!("item:{id}");
    if total.count == 0 {
        host::delete(&key);
        return Ok(());
    }
    save(&key, total)
}

fn load<T: DeserializeOwned>(key: &str) -> Result<Option<T>, String> {
    host::get(key).map(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())).transpose()
}

fn save<T: Serialize>(key: &str, value: &T) -> Result<(), String> {
    host::set(key, &serde_json::to_vec(value).map_err(|e| e.to_string())?);
    Ok(())
}
