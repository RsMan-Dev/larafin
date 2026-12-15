//! TVmaze's API, which needs no key. Answers are kept in the extension's store for a week; a refusal pauses every call for an hour.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Request, encode, host};
use serde::de::DeserializeOwned;

use crate::model::{Episode, Lookup, Season, Show, lookups, same_year};

const API: &str = "https://api.tvmaze.com";
const DAY: u64 = 24 * 3600;
const WEEK: u64 = 7 * DAY;
const HOUR: u64 = 3600;

/// The show of the item's TVmaze id, else of its IMDb or TheTVDB id, else of its name and year when it premiered that year.
pub fn find(ids: &HashMap<String, String>, name: &str, year: Option<i64>) -> Result<Option<Show>, String> {
    if let Some(id) = ids.get("Tvmaze").and_then(|id| id.parse::<u64>().ok()) {
        return show(id);
    }
    for lookup in lookups(ids, name, year) {
        let found = match &lookup {
            Lookup::Imdb(id) => by_id(&format!("lookup:imdb:{id}"), &format!("/lookup/shows?imdb={}", encode(id)))?,
            Lookup::Tvdb(id) => by_id(&format!("lookup:tvdb:{id}"), &format!("/lookup/shows?thetvdb={}", encode(id)))?,
            Lookup::Search(name, _) => match get(&format!("/singlesearch/shows?q={}", encode(name)))? {
                Some(body) => Some(parse(&body)?),
                None => None,
            },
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

/// The episode of a number; an absence is kept a day, the episode a week.
pub fn episode(id: u64, season: i64, number: i64) -> Result<Option<Episode>, String> {
    let key = format!("episode:{id}:{season}:{number}");
    let body = match fresh(&key, |body| if body.is_empty() { DAY } else { WEEK }) {
        Some(body) => body,
        None => {
            if fresh("backoff", |_| HOUR).is_some() {
                return Ok(None);
            }
            let body = get(&format!("/shows/{id}/episodebynumber?season={season}&number={number}"))?.unwrap_or_default();
            store(&key, &body);
            body
        }
    };
    (!body.is_empty()).then(|| parse(&body)).transpose()
}

/// The body kept under `key` when it is a week old at most, else a new one from `path`, which is kept.
fn cached(key: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some(body) = fresh(key, |_| WEEK) {
        return Ok(Some(body));
    }
    let Some(body) = get(path)? else { return Ok(None) };
    store(key, &body);
    Ok(Some(body))
}

/// The show a lookup by id gives, its TVmaze id kept a week under `key`, an absence too; not while paused.
fn by_id(key: &str, path: &str) -> Result<Option<Show>, String> {
    if let Some(stored) = fresh(key, |_| WEEK) {
        return std::str::from_utf8(&stored).ok().and_then(|id| id.parse().ok()).map_or(Ok(None), show);
    }
    if fresh("backoff", |_| HOUR).is_some() {
        return Ok(None);
    }
    let Some(body) = get(path)? else {
        store(key, &[]);
        return Ok(None);
    };
    let show: Show = parse(&body)?;
    store(&format!("show:{}", show.id), &body);
    store(key, show.id.to_string().as_bytes());
    Ok(Some(show))
}

/// A GET; a refusal (429) pauses the calls for an hour and fails this pass.
fn get(path: &str) -> Result<Option<Vec<u8>>, String> {
    if fresh("backoff", |_| HOUR).is_some() {
        return Ok(None);
    }
    let response = host::fetch(&Request::get(&format!("{API}{path}")))?;
    match response.status {
        404 => Ok(None),
        429 => {
            store("backoff", &[]);
            Err("TVmaze rate limit".into())
        }
        200..=299 => Ok(Some(response.body)),
        status => Err(format!("HTTP {status}")),
    }
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// The body stored under `key` when `ttl` of its body has not passed since it was stored.
fn fresh(key: &str, ttl: impl Fn(&[u8]) -> u64) -> Option<Vec<u8>> {
    let value = host::get(key)?;
    let (at, body) = value.split_at_checked(8)?;
    let at = u64::from_le_bytes(at.try_into().ok()?);
    (now().saturating_sub(at) < ttl(body)).then(|| body.to_vec())
}

/// The body with the time it was stored in front, for `fresh`.
fn store(key: &str, body: &[u8]) {
    let mut value = now().to_le_bytes().to_vec();
    value.extend_from_slice(body);
    host::set(key, &value);
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}
