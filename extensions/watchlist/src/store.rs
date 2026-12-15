//! Each user's list and options, in the extension's own store.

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

pub fn load(user: &str) -> Result<Vec<Entry>, String> {
    host::get(&format!("list:{user}")).map_or(Ok(Vec::new()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

pub fn save(user: &str, list: &[Entry]) -> Result<(), String> {
    host::set(&format!("list:{user}"), &serde_json::to_vec(list).map_err(|e| e.to_string())?);
    Ok(())
}

pub fn options(user: &str) -> Result<Options, String> {
    host::get(&format!("options:{user}")).map_or(Ok(Options::default()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

pub fn save_options(user: &str, options: &Options) -> Result<(), String> {
    host::set(&format!("options:{user}"), &serde_json::to_vec(options).map_err(|e| e.to_string())?);
    Ok(())
}
