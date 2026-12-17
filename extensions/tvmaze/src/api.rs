//! TVmaze's API, which needs no key. Answers are kept in the extension's cache for a week; a refusal pauses every call for an hour.

use std::collections::HashMap;

use larafin_sdk::{Request, encode, host};
use serde::de::DeserializeOwned;

use crate::model::{Episode, Lookup, Season, Show, lookups, same_year};

const API: &str = "https://api.tvmaze.com";
const DAY: u32 = 24 * 3600;
const WEEK: u32 = 7 * DAY;
const HOUR: u32 = 3600;
/// TVmaze's documented limit, 20 calls every 10 seconds an IP: each call waits its turn under it rather than meet a 429.
const RATE: (u32, u32) = (20, 10);

/// The show of the item's TVmaze id, else of its IMDb or TheTVDB id, else of its name and year when it premiered that year.
pub fn find(ids: &HashMap<String, String>, name: &str, year: Option<i64>) -> Result<Option<Show>, String> {
    if let Some(id) = ids.get("Tvmaze").and_then(|id| id.parse::<u64>().ok()) {
        return show(id);
    }
    for lookup in lookups(ids, name, year) {
        let found = match &lookup {
            Lookup::Imdb(id) => by_id(&format!("lookup:imdb:{id}"), &format!("/lookup/shows?imdb={}", encode(id)))?,
            Lookup::Tvdb(id) => by_id(&format!("lookup:tvdb:{id}"), &format!("/lookup/shows?thetvdb={}", encode(id)))?,
            Lookup::Search(name, _) => by_name(name)?,
        };
        let Some(show) = found else { continue };
        if let Lookup::Search(_, year) = lookup {
            if !same_year(&show, year) {
                continue;
            }
        }
        return Ok(Some(show));
    }
    Ok(None)
}

pub fn show(id: u64) -> Result<Option<Show>, String> {
    cached(&format!("show:{id}"), &format!("/shows/{id}"))?.map(|body| parse(&body)).transpose()
}

pub fn seasons(id: u64) -> Result<Vec<Season>, String> {
    let body = cached(&format!("seasons:{id}"), &format!("/shows/{id}/seasons"))?;
    Ok(body.map(|body| parse(&body)).transpose()?.unwrap_or_default())
}

/// The episode of a number, from the show's list: one call a show, not one an episode, so a series refresh stays under TVmaze's rate.
/// Only the fields read are kept, an hour: enough for the refresh pass that asks every episode, not a store of TVmaze.
pub fn episode(id: u64, season: i64, number: i64) -> Result<Option<Episode>, String> {
    let key = format!("episodes:{id}");
    let episodes: Vec<Episode> = match host::cache_get(&key) {
        Some(text) => parse(text.as_bytes())?,
        None => {
            let Some(body) = get(&format!("/shows/{id}/episodes"))? else { return Ok(None) };
            let episodes: Vec<Episode> = parse(&body)?;
            host::cache_put(&key, &serde_json::to_string(&episodes).map_err(|e| e.to_string())?, HOUR);
            episodes
        }
    };
    Ok(episodes.into_iter().find(|episode| episode.season == Some(season) && episode.number == Some(number)))
}

/// The body cached under `key` when it is a week old at most, else a new one from `path`, which is cached.
fn cached(key: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some(body) = host::cache_get(key) {
        return Ok(Some(body.into_bytes()));
    }
    let Some(body) = get(path)? else { return Ok(None) };
    store(key, &body, WEEK);
    Ok(Some(body))
}

/// The show named `name`; an absence is kept three days under its search key, and no call is made while paused.
fn by_name(name: &str) -> Result<Option<Show>, String> {
    let key = format!("search:{name}");
    if host::cache_get(&key).is_some() || host::cache_get("backoff").is_some() {
        return Ok(None);
    }
    let Some(body) = get(&format!("/singlesearch/shows?q={}", encode(name)))? else {
        host::cache_put(&key, "", 3 * DAY);
        return Ok(None);
    };
    parse(&body).map(Some)
}

/// The show a lookup by id gives, its TVmaze id cached a week under `key`, an absence too; not while paused.
fn by_id(key: &str, path: &str) -> Result<Option<Show>, String> {
    if let Some(stored) = host::cache_get(key) {
        return stored.parse::<u64>().ok().map_or(Ok(None), show);
    }
    if host::cache_get("backoff").is_some() {
        return Ok(None);
    }
    let Some(body) = get(path)? else {
        host::cache_put(key, "", WEEK);
        return Ok(None);
    };
    let show: Show = parse(&body)?;
    store(&format!("show:{}", show.id), &body, WEEK);
    host::cache_put(key, &show.id.to_string(), WEEK);
    Ok(Some(show))
}

/// A GET; a refusal (429) pauses the calls for an hour and fails this pass.
fn get(path: &str) -> Result<Option<Vec<u8>>, String> {
    if host::cache_get("backoff").is_some() {
        return Ok(None);
    }
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err("TVmaze busy: no turn within 20 s".into());
    }
    let response = host::fetch(&Request::get(&format!("{API}{path}")))?;
    match response.status {
        404 => Ok(None),
        429 => {
            host::cache_put("backoff", "", HOUR);
            Err("TVmaze rate limit".into())
        }
        200..=299 => Ok(Some(response.body)),
        status => Err(format!("HTTP {status}")),
    }
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// Keeps `body` under `key` when it is text; another body is asked again next time.
fn store(key: &str, body: &[u8], seconds: u32) {
    if let Ok(text) = std::str::from_utf8(body) {
        host::cache_put(key, text, seconds);
    }
}
