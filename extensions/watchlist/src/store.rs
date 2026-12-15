//! Each user's list, one key per title (`{user}:{id}`), and options, in the extension's own store.

use larafin_sdk::host;
use serde::{Deserialize, Serialize};

use crate::list::Entry;

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub remove_when_watched: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { remove_when_watched: true }
    }
}

/// The list of a user, the first added first, read in one query.
pub fn load(user: &str) -> Result<Vec<Entry>, String> {
    let mut list = host::values(&format!("{user}:"))
        .iter()
        .map(|(_, value)| serde_json::from_slice(value).map_err(|e| e.to_string()))
        .collect::<Result<Vec<Entry>, String>>()?;
    list.sort_by_key(|e| e.added);
    Ok(list)
}

pub fn get(user: &str, id: &str) -> Result<Option<Entry>, String> {
    host::get(&format!("{user}:{id}")).map(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())).transpose()
}

pub fn put(user: &str, entry: &Entry) -> Result<(), String> {
    host::set(&format!("{user}:{}", entry.id), &serde_json::to_vec(entry).map_err(|e| e.to_string())?);
    Ok(())
}

pub fn remove(user: &str, id: &str) {
    host::delete(&format!("{user}:{id}"));
}

pub fn count(user: &str) -> usize {
    host::keys(&format!("{user}:")).len()
}

/// Moves the list of the former blob per user (`list:{user}`) to a key per title.
pub fn migrate(user: &str) -> Result<(), String> {
    let old = format!("list:{user}");
    let Some(bytes) = host::get(&old) else { return Ok(()) };
    let list: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    for entry in &list {
        put(user, entry)?;
    }
    host::delete(&old);
    Ok(())
}

pub fn options(user: &str) -> Result<Options, String> {
    host::get(&format!("options:{user}")).map_or(Ok(Options::default()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

pub fn save_options(user: &str, options: &Options) -> Result<(), String> {
    host::set(&format!("options:{user}"), &serde_json::to_vec(options).map_err(|e| e.to_string())?);
    Ok(())
}
