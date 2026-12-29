//! The match a remote search returns and the search it is made from, shared by every provider.

use std::collections::BTreeMap;

use serde::Serialize;

/// A match as the remote search lists it, and as the apply takes it back.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct RemoteSearchResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub provider_ids: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_number_end: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default)]
    pub search_provider_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<Box<RemoteSearchResult>>,
    #[serde(default)]
    pub artists: Vec<RemoteSearchResult>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
pub struct SearchInfo {
    pub name: Option<String>,
    pub year: Option<i32>,
    pub provider_ids: BTreeMap<String, String>,
    pub metadata_language: Option<String>,
    pub album_artists: Vec<RemoteSearchResult>,
}

/// The search a scan or a refresh sends for an item: its name, year and ids.
pub fn search_info(name: Option<String>, year: Option<i32>, provider_ids: BTreeMap<String, String>) -> SearchInfo {
    SearchInfo { name, year, provider_ids, ..Default::default() }
}

impl RemoteSearchResult {
    pub fn provider_ids(&self) -> &BTreeMap<String, String> {
        &self.provider_ids
    }
}

/// The value under a provider id key, whatever the key's case.
pub fn id<'a>(ids: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    ids.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

/// The TMDB id, only when it is digits: it goes into a request path.
pub fn tmdb_id(ids: &BTreeMap<String, String>) -> Option<&str> {
    id(ids, "Tmdb").filter(|i| i.bytes().all(|b| b.is_ascii_digit()))
}

/// A TMDB or MusicBrainz date ("1979", "1979-05", "1979-05-25") as the UTC premiere date Jellyfin shows.
pub fn premiere(date: &str) -> Option<String> {
    let mut parts = date.split('-');
    let year = parts.next().filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))?;
    let month = parts.next().unwrap_or("01");
    let day = parts.next().unwrap_or("01");
    Some(format!("{year}-{month:0>2}-{day:0>2}T00:00:00.0000000Z"))
}

