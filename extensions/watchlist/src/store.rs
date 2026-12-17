//! Each user's lists: "Ma liste" (`default`) keeps one key per title (`{user}:{id}`), the named lists one per title too (`{user}@{list}:{id}`), and their names under `lists:{user}`.

use larafin_sdk::host;
use serde::{Deserialize, Serialize};

use crate::list::Entry;

pub const DEFAULT: &str = "default";
pub const MAX_LISTS: usize = 50;

#[derive(Clone, Serialize, Deserialize)]
pub struct List {
    pub id: String,
    pub name: String,
}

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

/// The key prefix of a list's titles: `{user}:` for the default list, which predates the named ones.
pub fn prefix(user: &str, list: &str) -> String {
    if list == DEFAULT { format!("{user}:") } else { format!("{user}@{list}:") }
}

/// The list of a user, the first added first, read in one query.
pub fn load(user: &str, list: &str) -> Result<Vec<Entry>, String> {
    let mut entries = host::values(&prefix(user, list))
        .iter()
        .map(|(_, value)| serde_json::from_slice(value).map_err(|e| e.to_string()))
        .collect::<Result<Vec<Entry>, String>>()?;
    entries.sort_by_key(|e| e.added);
    Ok(entries)
}

pub fn get(user: &str, list: &str, id: &str) -> Result<Option<Entry>, String> {
    host::get(&format!("{}{id}", prefix(user, list))).map(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())).transpose()
}

pub fn put(user: &str, list: &str, entry: &Entry) -> Result<(), String> {
    host::set(&format!("{}{}", prefix(user, list), entry.id), &serde_json::to_vec(entry).map_err(|e| e.to_string())?);
    Ok(())
}

pub fn remove(user: &str, list: &str, id: &str) {
    host::delete(&format!("{}{id}", prefix(user, list)));
}

pub fn count(user: &str, list: &str) -> usize {
    host::keys(&prefix(user, list)).len()
}

/// Drops every title of a list.
pub fn clear(user: &str, list: &str) {
    for key in host::keys(&prefix(user, list)) {
        host::delete(&key);
    }
}

/// The named lists of a user, in the order they were made.
pub fn lists(user: &str) -> Result<Vec<List>, String> {
    host::get(&format!("lists:{user}")).map_or(Ok(Vec::new()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

pub fn save_lists(user: &str, lists: &[List]) -> Result<(), String> {
    host::set(&format!("lists:{user}"), &serde_json::to_vec(lists).map_err(|e| e.to_string())?);
    Ok(())
}

/// The lists holding the title, the default one first.
pub fn lists_of(user: &str, item: &str) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    for list in std::iter::once(DEFAULT.to_string()).chain(lists(user)?.into_iter().map(|l| l.id)) {
        if get(user, &list, item)?.is_some() {
            found.push(list);
        }
    }
    Ok(found)
}

/// Moves the list of the former blob per user (`list:{user}`) to a key per title.
pub fn migrate(user: &str) -> Result<(), String> {
    let old = format!("list:{user}");
    let Some(bytes) = host::get(&old) else { return Ok(()) };
    let list: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    for entry in &list {
        put(user, DEFAULT, entry)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_prefix_never_takes_a_named_list() {
        assert!(!prefix("u", "abc").starts_with(&prefix("u", DEFAULT)));
        assert!(!"u@abc:item".starts_with(&prefix("u", DEFAULT)));
        assert!("u@abc:item".starts_with(&prefix("u", "abc")));
    }
}
