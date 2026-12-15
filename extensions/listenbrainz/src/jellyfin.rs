//! The library's items as the extension reads them.

use std::collections::HashMap;

use larafin_sdk::{Request, host};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(rename = "Type")]
    pub kind: String,
    pub name: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub artists: Option<Vec<String>>,
    pub run_time_ticks: Option<u64>,
    pub provider_ids: HashMap<String, String>,
}

impl Item {
    /// The artist ListenBrainz hears: the album's artist, else the track's first artist.
    pub fn artist(&self) -> Option<&str> {
        self.album_artist.as_deref().filter(|a| !a.is_empty()).or_else(|| self.artists.as_ref()?.first().map(String::as_str))
    }

    /// The length in seconds.
    pub fn seconds(&self) -> u64 {
        self.run_time_ticks.unwrap_or(0) / 10_000_000
    }
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}
