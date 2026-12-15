//! Finds a track's lyrics on LRCLIB: the synced ones (LRC) when there are some, else the plain ones.

use larafin_sdk::{Extension, Request, Response, host};
use serde::Deserialize;

const API: &str = "https://lrclib.net/api";
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    prefer_synced: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { prefer_synced: true }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    album: Option<String>,
    album_artist: Option<String>,
    #[serde(default)]
    artists: Vec<String>,
    run_time_ticks: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

fn get(path: &str, query: &[(&str, String)]) -> Result<Response, String> {
    let query: Vec<String> = query.iter().map(|(key, value)| format!("{key}={}", larafin_sdk::encode(value))).collect();
    host::fetch(&Request::get(&format!("{API}/{path}?{}", query.join("&"))).with_header("User-Agent", AGENT))
}

/// The record of the track: LRCLIB's exact match, else the first search result of the same length.
fn lookup(item: &Item) -> Result<Option<Record>, String> {
    let seconds = item.run_time_ticks.map(|ticks| ticks / 10_000_000);
    let Some(artist) = item.artists.first().or(item.album_artist.as_ref()).cloned() else { return Ok(None) };
    let mut query = vec![("artist_name", artist.clone()), ("track_name", item.name.clone())];
    query.extend(item.album.clone().map(|album| ("album_name", album)));
    query.extend(seconds.map(|s| ("duration", s.to_string())));
    let response = get("get", &query)?;
    if response.status != 404 {
        return response.parse().map(Some);
    }
    let records: Vec<Record> = get("search", &[("track_name", item.name.clone()), ("artist_name", artist)])?.parse()?;
    Ok(closest(records, seconds.map(|s| s as f64)))
}

fn closest(records: Vec<Record>, seconds: Option<f64>) -> Option<Record> {
    records.into_iter().find(|record| seconds.is_none_or(|s| record.duration.is_some_and(|d| (d - s).abs() <= 2.0)))
}

fn lyrics_of(record: Record, prefer_synced: bool) -> Option<String> {
    if record.instrumental {
        return None;
    }
    let keep = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    let (synced, plain) = (keep(record.synced_lyrics), keep(record.plain_lyrics));
    if prefer_synced { synced.or(plain) } else { plain.or(synced) }
}

pub struct Lrclib;

impl Extension for Lrclib {
    fn find_lyrics(item: String) -> Result<Option<String>, String> {
        let item: Item = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        if item.kind != "Audio" {
            return Ok(None);
        }
        let settings = larafin_sdk::settings::<Settings>()?;
        Ok(lookup(&item)?.and_then(|record| lyrics_of(record, settings.prefer_synced)))
    }
}

larafin_sdk::export!(Lrclib);

#[cfg(test)]
mod tests {
    use super::*;

    fn record(duration: f64) -> Record {
        Record { duration: Some(duration), instrumental: false, synced_lyrics: None, plain_lyrics: Some(duration.to_string()) }
    }

    #[test]
    fn closest_takes_the_first_result_within_two_seconds() {
        let found = closest(vec![record(200.0), record(181.5), record(183.0)], Some(182.0)).unwrap();
        assert_eq!(found.duration, Some(181.5));
        assert!(closest(vec![record(200.0)], Some(182.0)).is_none());
        assert_eq!(closest(vec![record(200.0)], None).unwrap().duration, Some(200.0));
    }

    #[test]
    fn synced_lyrics_win_unless_plain_is_preferred() {
        let both = || Record { duration: None, instrumental: false, synced_lyrics: Some("[00:01.00]a".into()), plain_lyrics: Some("a".into()) };
        assert_eq!(lyrics_of(both(), true).as_deref(), Some("[00:01.00]a"));
        assert_eq!(lyrics_of(both(), false).as_deref(), Some("a"));
        let plain = Record { synced_lyrics: Some(String::new()), ..both() };
        assert_eq!(lyrics_of(plain, true).as_deref(), Some("a"));
        let instrumental = Record { instrumental: true, ..both() };
        assert_eq!(lyrics_of(instrumental, true), None);
    }
}
