//! The library's items as the extension reads them, and the favourites it sets.

use larafin_sdk::{Request, host};
use serde::Deserialize;

const PAGE: usize = 200;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub name: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub artists: Option<Vec<String>>,
    pub run_time_ticks: Option<u64>,
}

impl Item {
    /// The artist Last.fm hears: the track's first artist, else the album's.
    pub fn artist(&self) -> Option<&str> {
        let track = self.artists.as_ref().and_then(|a| a.first()).map(String::as_str).filter(|a| !a.is_empty());
        track.or_else(|| self.album_artist.as_deref().filter(|a| !a.is_empty()))
    }

    /// The length in seconds.
    pub fn seconds(&self) -> u64 {
        self.run_time_ticks.unwrap_or(0) / 10_000_000
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Item>,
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

/// Every item of `query` in the user's view, page by page.
pub fn list(user: &str, query: &str) -> Result<Vec<Item>, String> {
    let mut all = Vec::new();
    loop {
        let path = format!("/Users/{user}/Items?{query}&Recursive=true&SortBy=SortName&StartIndex={}&Limit={PAGE}", all.len());
        let page: Page = host::api(&Request::get(&path))?.parse()?;
        let full = page.items.len() == PAGE;
        all.extend(page.items);
        if !full {
            return Ok(all);
        }
    }
}

/// Marks the item a favourite of `user`.
pub fn favorite(user: &str, item: &str) -> Result<(), String> {
    let mut request = Request::get(&format!("/Users/{user}/FavoriteItems/{item}"));
    request.method = "POST".into();
    let answer = host::api(&request)?;
    if (200..300).contains(&answer.status) { Ok(()) } else { Err(format!("HTTP {}", answer.status)) }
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

    #[test]
    fn the_artist_is_the_first_artist_else_the_album_artist() {
        let both = Item { album_artist: Some("Album".into()), artists: Some(vec!["Track".into()]), ..Item::default() };
        assert_eq!(both.artist(), Some("Track"));
        let empty = Item { album_artist: Some("Album".into()), artists: Some(vec![String::new()]), ..Item::default() };
        assert_eq!(empty.artist(), Some("Album"));
        assert_eq!(Item::default().artist(), None);
    }
}
