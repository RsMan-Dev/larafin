//! TheTVDB's v4 API. The token and the answers live in the extension's store; the key and the token are never logged.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Request, encode, host};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::Settings;
use crate::model::{ArtworkType, Envelope, Episode, EpisodesData, Hit, Login, RemoteHit, Season, Series, id_of, normalize};

const API: &str = "https://api4.thetvdb.com/v4";
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";
const DAY: u64 = 24 * 3600;

pub fn series(settings: &Settings, id: u64) -> Result<Option<Series>, String> {
    cached(settings, &format!("series:{id}"), &format!("/series/{id}/extended?meta=translations"), 7 * DAY)
}

pub fn season(settings: &Settings, id: u64) -> Result<Option<Season>, String> {
    cached(settings, &format!("season:{id}"), &format!("/seasons/{id}/extended?meta=translations"), 7 * DAY)
}

pub fn episode(settings: &Settings, id: u64) -> Result<Option<Episode>, String> {
    cached(settings, &format!("episode:{id}"), &format!("/episodes/{id}/extended?meta=translations"), 7 * DAY)
}

pub fn artwork_types(settings: &Settings) -> Result<Option<Vec<ArtworkType>>, String> {
    cached(settings, "artwork_types", "/artwork/types", 30 * DAY)
}

/// The id of the episode `number` of season `season` in the episode order `order` (`default`, `dvd`, `absolute` or `official`).
pub fn episode_id(settings: &Settings, series: u64, order: &str, season: i64, number: i64) -> Result<Option<u64>, String> {
    let order = match order {
        "dvd" | "absolute" | "official" => order,
        _ => "default",
    };
    id_cached(&format!("episode_id:{series}:{order}:{season}:{number}"), || {
        let path = format!("/series/{series}/episodes/{order}?page=0&season={season}&episodeNumber={number}");
        let Some(body) = get(settings, &path)? else { return Ok(None) };
        Ok(parse::<Envelope<EpisodesData>>(&body)?.data.episodes.first().map(|episode| episode.id))
    })
}

/// The series of an IMDb id, kept for 30 days; an absence for a day.
pub fn remote(settings: &Settings, imdb: &str) -> Result<Option<u64>, String> {
    id_cached(&format!("remote:{imdb}"), || {
        let Some(body) = get(settings, &format!("/search/remoteid/{}", encode(imdb)))? else { return Ok(None) };
        Ok(parse::<Envelope<Vec<RemoteHit>>>(&body)?.data.iter().find_map(|hit| hit.series.as_ref().map(|series| series.id)))
    })
}

/// The series of a name and year, when exactly one result has the same name once normalized.
pub fn search(settings: &Settings, name: &str, year: Option<i64>) -> Result<Option<u64>, String> {
    let wanted = normalize(name);
    if wanted.is_empty() {
        return Ok(None);
    }
    id_cached(&format!("search:{name}:{}", year.map(|year| year.to_string()).unwrap_or_default()), || {
        let mut path = format!("/search?query={}&type=series", encode(name));
        if let Some(year) = year {
            path = format!("{path}&year={year}");
        }
        let Some(body) = get(settings, &path)? else { return Ok(None) };
        let hits = parse::<Envelope<Vec<Hit>>>(&body)?.data;
        let mut ids = hits.iter().filter(|hit| normalize(&hit.name) == wanted).filter_map(|hit| id_of(&hit.tvdb_id));
        Ok(match (ids.next(), ids.next()) {
            (Some(id), None) => Some(id),
            _ => None,
        })
    })
}

/// The id `find` gives, kept under `key` for 30 days, an absence for a day; a failed `find` is not kept.
fn id_cached(key: &str, find: impl FnOnce() -> Result<Option<u64>, String>) -> Result<Option<u64>, String> {
    let stored = match fresh(key, |body| if body.is_empty() { DAY } else { 30 * DAY }) {
        Some(stored) => stored,
        None => {
            let id = find()?.map(|id| id.to_string()).unwrap_or_default();
            store(key, id.as_bytes());
            id.into_bytes()
        }
    };
    Ok(std::str::from_utf8(&stored).ok().and_then(|id| id.parse().ok()))
}

/// The `data` of a GET answer, kept under `key` for `ttl` seconds.
fn cached<T: DeserializeOwned>(settings: &Settings, key: &str, path: &str, ttl: u64) -> Result<Option<T>, String> {
    let body = match fresh(key, |_| ttl) {
        Some(body) => body,
        None => {
            let Some(body) = get(settings, path)? else { return Ok(None) };
            store(key, &body);
            body
        }
    };
    Ok(Some(parse::<Envelope<T>>(&body)?.data))
}

/// A GET with the token; a refused token is replaced once.
fn get(settings: &Settings, path: &str) -> Result<Option<Vec<u8>>, String> {
    for _ in 0..2 {
        let bearer = format!("Bearer {}", token(settings)?);
        let request = Request::get(&format!("{API}{path}")).with_header("Authorization", &bearer).with_header("User-Agent", AGENT);
        let response = host::fetch(&request)?;
        match response.status {
            401 => host::delete("token"),
            404 => return Ok(None),
            429 => return Err("TheTVDB rate limit".into()),
            200..=299 => return Ok(Some(response.body)),
            status => return Err(format!("HTTP {status}")),
        }
    }
    Err("TheTVDB refused the token".into())
}

/// The stored token when it is less than 25 days old, else a new one from `/login`, which is kept.
fn token(settings: &Settings) -> Result<String, String> {
    if let Some(token) = fresh("token", |_| 25 * DAY) {
        return String::from_utf8(token).map_err(|e| e.to_string());
    }
    let mut body = json!({ "apikey": settings.api_key });
    if !settings.pin.is_empty() {
        body["pin"] = json!(settings.pin);
    }
    let response = host::fetch(&Request::post_json(&format!("{API}/login"), &body).with_header("User-Agent", AGENT))?;
    if !(200..300).contains(&response.status) {
        return Err(format!("TheTVDB login: HTTP {}", response.status));
    }
    let token = parse::<Envelope<Login>>(&response.body)?.data.token;
    store("token", token.as_bytes());
    Ok(token)
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// The body stored under `key` when `ttl` of its body has not passed since it was stored.
fn fresh(key: &str, ttl: impl Fn(&[u8]) -> u64) -> Option<Vec<u8>> {
    let stored = host::get(key)?;
    let (at, body) = stored.split_at_checked(8)?;
    let at = u64::from_le_bytes(at.try_into().ok()?);
    (now().saturating_sub(at) < ttl(body)).then(|| body.to_vec())
}

fn store(key: &str, body: &[u8]) {
    let mut stored = now().to_le_bytes().to_vec();
    stored.extend_from_slice(body);
    host::set(key, &stored);
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}
