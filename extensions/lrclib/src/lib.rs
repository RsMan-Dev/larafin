//! Finds a track's lyrics on LRCLIB: the synced ones (LRC) when there are some, else the plain ones.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, Request, Response, host};
use serde::Deserialize;

const API: &str = "https://lrclib.net/api";
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";
const DAY: u64 = 24 * 3600;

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

/// A GET's answer; none when LRCLIB has nothing (404), an error for any other status that is not 2xx.
fn get(path: &str, query: &[(&str, String)]) -> Result<Option<Response>, String> {
    let query: Vec<String> = query.iter().map(|(key, value)| format!("{key}={}", larafin_sdk::encode(value))).collect();
    let response = host::fetch(&Request::get(&format!("{API}/{path}?{}", query.join("&"))).with_header("User-Agent", AGENT))?;
    match response.status {
        404 => Ok(None),
        200..=299 => Ok(Some(response)),
        status => Err(format!("LRCLIB HTTP {status}")),
    }
}

/// The record of the track: LRCLIB's exact match, else the first search result of the same length.
fn lookup(item: &Item, artist: &str, seconds: Option<u64>) -> Result<Option<Record>, String> {
    let mut query = vec![("artist_name", artist.to_owned()), ("track_name", item.name.clone())];
    query.extend(item.album.clone().map(|album| ("album_name", album)));
    query.extend(seconds.map(|s| ("duration", s.to_string())));
    if let Some(response) = get("get", &query)? {
        return response.parse().map(Some);
    }
    let Some(response) = get("search", &[("track_name", item.name.clone()), ("artist_name", artist.to_owned())])? else { return Ok(None) };
    Ok(closest(response.parse()?, seconds.map(|s| s as f64)))
}

/// The answer under `key` when it is young enough: a week and a month for lyrics found, three days for none.
fn fresh(key: &str) -> Option<Vec<u8>> {
    let stored = host::get(key)?;
    let (at, body) = stored.split_at_checked(8)?;
    let at = u64::from_le_bytes(at.try_into().ok()?);
    let ttl = if body.is_empty() { 3 * DAY } else { 30 * DAY };
    (now().saturating_sub(at) < ttl).then(|| body.to_vec())
}

fn store(key: &str, body: &[u8]) {
    let mut stored = now().to_le_bytes().to_vec();
    stored.extend_from_slice(body);
    host::set(key, &stored);
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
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
        let Some(artist) = item.artists.first().or(item.album_artist.as_ref()) else { return Ok(None) };
        let seconds = item.run_time_ticks.map(|ticks| ticks / 10_000_000);
        let key = format!(
            "lyrics:{}|{}|{}|{}",
            artist.to_lowercase(),
            item.name.to_lowercase(),
            item.album.as_deref().unwrap_or_default().to_lowercase(),
            seconds.map(|s| s.to_string()).unwrap_or_default()
        );
        let text = match fresh(&key) {
            Some(text) => text,
            None => {
                let settings = larafin_sdk::settings::<Settings>()?;
                let found = lookup(&item, artist, seconds)?.and_then(|record| lyrics_of(record, settings.prefer_synced)).unwrap_or_default();
                store(&key, found.as_bytes());
                found.into_bytes()
            }
        };
        Ok(String::from_utf8(text).ok().filter(|text| !text.is_empty()))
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
