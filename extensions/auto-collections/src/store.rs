//! The rules, and the collection each one owns, in the extension's store.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::host;
use serde::de::DeserializeOwned;

use crate::rules::Rule;

fn read<T: DeserializeOwned>(key: &str) -> Option<T> {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn rule(id: &str) -> Option<Rule> {
    read(&format!("rule:{id}"))
}

pub fn all() -> Vec<Rule> {
    host::values("rule:").into_iter().filter_map(|(_, b)| serde_json::from_slice(&b).ok()).collect()
}

pub fn save(rule: &Rule) {
    host::set(&format!("rule:{}", rule.id), &serde_json::to_vec(rule).unwrap_or_default());
    host::cache_forget(&format!("preview:{}", rule.id));
}

/// Forgets the rule; its collection stays, as the administrator left it.
pub fn delete(id: &str) {
    for key in [format!("rule:{id}"), format!("collection:{id}")] {
        host::delete(&key);
    }
    host::cache_forget(&format!("preview:{id}"));
}

pub fn new_id() -> String {
    format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

pub fn collection(id: &str) -> Option<String> {
    host::get(&format!("collection:{id}")).and_then(|b| String::from_utf8(b).ok())
}

pub fn set_collection(id: &str, collection: &str) {
    host::set(&format!("collection:{id}"), collection.as_bytes());
}
