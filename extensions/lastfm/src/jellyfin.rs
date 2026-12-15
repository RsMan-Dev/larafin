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
    /// The artist Last.fm hears: the album's artist, else the track's first artist.
    pub fn artist(&self) -> Option<&str> {
        self.album_artist.as_deref().filter(|a| !a.is_empty()).or_else(|| self.artists.as_ref()?.first().map(String::as_str))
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
    fn the_artist_is_the_album_artist_else_the_first_artist() {
        let both = Item { album_artist: Some("Album".into()), artists: Some(vec!["Track".into()]), ..Item::default() };
        assert_eq!(both.artist(), Some("Album"));
        let empty = Item { album_artist: Some(String::new()), artists: Some(vec!["Track".into(), "Other".into()]), ..Item::default() };
        assert_eq!(empty.artist(), Some("Track"));
        assert_eq!(Item::default().artist(), None);
    }
}
