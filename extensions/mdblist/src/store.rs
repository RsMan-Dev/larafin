//! The lists an administrator added, and the error of each one's last sync.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::host;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct List {
    pub id: String,
    pub source: String,
    pub name: String,
    pub collection_id: Option<String>,
}

pub fn list(id: &str) -> Option<List> {
    host::get(&format!("list:{id}")).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn all() -> Vec<List> {
    host::keys("list:").iter().filter_map(|k| host::get(k)).filter_map(|b| serde_json::from_slice(&b).ok()).collect()
}

pub fn save(list: &List) {
    host::set(&format!("list:{}", list.id), &serde_json::to_vec(list).unwrap_or_default());
}

/// Forgets the list; its collection stays, as the administrator left it.
pub fn delete(id: &str) {
    host::delete(&format!("list:{id}"));
    host::delete(&format!("error:{id}"));
}

pub fn new_id() -> String {
    format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

pub fn error(id: &str) -> Option<String> {
    host::get(&format!("error:{id}")).and_then(|b| String::from_utf8(b).ok())
}

pub fn set_error(id: &str, error: Option<&str>) {
    match error {
        Some(text) => host::set(&format!("error:{id}"), text.as_bytes()),
        None => host::delete(&format!("error:{id}")),
    }
}

/// Keeps the collection a sync made, unless the list was deleted meanwhile.
pub fn set_collection(id: &str, collection: &str) {
    if let Some(mut list) = list(id) {
        list.collection_id = Some(collection.into());
        save(&list);
    }
}
