//! Each user's notes and each item's total, in the extension's own store.

use larafin_sdk::host;
use serde::{Serialize, de::DeserializeOwned};

use crate::ratings::{Notes, Total};

pub fn notes(user: &str) -> Result<Notes, String> {
    load(&format!("user:{user}"))
}

pub fn save_notes(user: &str, notes: &Notes) -> Result<(), String> {
    save(&format!("user:{user}"), notes)
}

pub fn total(id: &str) -> Result<Total, String> {
    load(&format!("item:{id}"))
}

pub fn save_total(id: &str, total: &Total) -> Result<(), String> {
    let key = format!("item:{id}");
    if total.count == 0 {
        host::delete(&key);
        return Ok(());
    }
    save(&key, total)
}

fn load<T: DeserializeOwned + Default>(key: &str) -> Result<T, String> {
    host::get(key).map_or(Ok(T::default()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

fn save<T: Serialize>(key: &str, value: &T) -> Result<(), String> {
    host::set(key, &serde_json::to_vec(value).map_err(|e| e.to_string())?);
    Ok(())
}
