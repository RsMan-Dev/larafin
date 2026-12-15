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

/// Seconds an item's type is kept in larafin's cache: it never changes, so a day is one read per item.
const KIND_TTL: u32 = 24 * 3600;

fn kind_key(id: &str) -> String {
    format!("kind:{id}")
}

/// Whether a remembered type says the item is not a track, so it needs no read.
fn skipped(kind: Option<&str>) -> bool {
    kind.is_some_and(|kind| kind != "Audio")
}

/// The item when it is a track: its type is remembered, so an item that is not one costs no read after the first.
pub fn track(id: &str) -> Result<Option<Item>, String> {
    if skipped(host::cache_get(&kind_key(id)).as_deref()) {
        return Ok(None);
    }
    let item = item(id)?;
    host::cache_put(&kind_key(id), &item.kind, KIND_TTL);
    Ok((item.kind == "Audio").then_some(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_remembered_non_track_is_skipped() {
        assert!(skipped(Some("Movie")));
        assert!(!skipped(Some("Audio")));
        assert!(!skipped(None));
    }
}
