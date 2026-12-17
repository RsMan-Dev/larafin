//! TheTVDB's v4 API. The token and the answers live in the extension's cache; the key and the token are never logged.

use larafin_sdk::{Request, encode, host};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::Settings;
use crate::model::{ArtworkType, Envelope, Episode, EpisodesData, Hit, Login, RemoteHit, Season, Series, id_of, normalize};

const API: &str = "https://api4.thetvdb.com/v4";
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";
const HOUR: u32 = 3600;
const DAY: u32 = 24 * 3600;
/// How long a refused login is not tried again.
const LOGIN_REFUSAL: u32 = 10 * 60;
/// TheTVDB documents no limit; 10 calls a second is a modest pace of our own. Each call waits its turn under it.
const RATE: (u32, u32) = (10, 1);

pub fn series(settings: &Settings, id: u64) -> Result<Option<Series>, String> {
    cached(settings, &format!("series:{id}"), &format!("/series/{id}/extended?meta=translations"), 7 * DAY)
}

/// The id of the official season `number` of a series, kept 30 days, so that a season does not read the whole series.
pub fn season_id(settings: &Settings, show: u64, number: i64) -> Result<Option<u64>, String> {
    id_cached(&format!("season_id:{show}:{number}"), || Ok(series(settings, show)?.and_then(|series| crate::model::season_id(&series, number))))
}

pub fn season(settings: &Settings, id: u64) -> Result<Option<Season>, String> {
    cached(settings, &format!("season:{id}"), &format!("/seasons/{id}/extended"), 7 * DAY)
}

pub fn episode(settings: &Settings, id: u64) -> Result<Option<Episode>, String> {
    cached(settings, &format!("episode:{id}"), &format!("/episodes/{id}/extended?meta=translations"), 7 * DAY)
}

pub fn artwork_types(settings: &Settings) -> Result<Option<Vec<ArtworkType>>, String> {
    cached(settings, "artwork_types", "/artwork/types", 30 * DAY)
}

/// The id of the episode `number` of season `season` in the episode order `order` (`default`, `dvd`, `absolute` or `official`).
pub fn episode_id(settings: &Settings, series: u64, order: &str, season: i64, number: i64) -> Result<Option<u64>, String> {
    let order = episode_order(order);
    id_cached(&format!("episode_id:{series}:{order}:{season}:{number}"), || {
        let path = format!("/series/{series}/episodes/{order}?page=0&season={season}&episodeNumber={number}");
        let Some(body) = get(settings, &path)? else { return Ok(None) };
        Ok(parse::<Envelope<EpisodesData>>(&body)?.data.episodes.first().map(|episode| episode.id))
    })
}

/// The episode order `name` gives, `default` for any unknown name.
fn episode_order(name: &str) -> &str {
    match name {
        "dvd" | "absolute" | "official" => name,
        _ => "default",
    }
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

/// The id `find` gives, cached under `key` for 30 days, an absence for a day; a failed `find` is not cached.
fn id_cached(key: &str, find: impl FnOnce() -> Result<Option<u64>, String>) -> Result<Option<u64>, String> {
    if let Some(id) = host::cache_get(key) {
        return Ok(id.parse().ok());
    }
    let id = find()?;
    let text = id.map(|id| id.to_string()).unwrap_or_default();
    host::cache_put(key, &text, if text.is_empty() { DAY } else { 30 * DAY });
    Ok(id)
}

/// The `data` of a GET answer, cached under `key` for `ttl` seconds.
fn cached<T: DeserializeOwned>(settings: &Settings, key: &str, path: &str, ttl: u32) -> Result<Option<T>, String> {
    let body = match host::cache_get(key) {
        Some(body) => body.into_bytes(),
        None => {
            let Some(body) = get(settings, path)? else { return Ok(None) };
            store(key, &body, ttl);
            body
        }
    };
    Ok(Some(parse::<Envelope<T>>(&body)?.data))
}

/// A GET with the token; a refused token is replaced once, and a rate limit (429) pauses the calls for an hour.
/// The pause is a failure, not an absence: the callers do not cache it.
fn get(settings: &Settings, path: &str) -> Result<Option<Vec<u8>>, String> {
    if host::cache_get("backoff").is_some() {
        return Err("TheTVDB rate limit".into());
    }
    for _ in 0..2 {
        let bearer = format!("Bearer {}", token(settings)?);
        let request = Request::get(&format!("{API}{path}")).with_header("Authorization", &bearer).with_header("User-Agent", AGENT);
        if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
            return Err("TheTVDB busy: no turn within 20 s".into());
        }
        let response = host::fetch(&request)?;
        match response.status {
            401 => host::cache_forget("token"),
            404 => return Ok(None),
            429 => {
                host::cache_put("backoff", "", HOUR);
                return Err("TheTVDB rate limit".into());
            }
            200..=299 => return Ok(Some(response.body)),
            status => return Err(format!("HTTP {status}")),
        }
    }
    Err("TheTVDB refused the token".into())
}

/// The cached token when it is less than 25 days old, else a new one from `/login`, which is cached.
fn token(settings: &Settings) -> Result<String, String> {
    if let Some(token) = host::cache_get("token") {
        return Ok(token);
    }
    if let Some(status) = host::cache_get("login_refused") {
        return Err(format!("TheTVDB login: HTTP {status}"));
    }
    let mut body = json!({ "apikey": settings.api_key });
    if !settings.pin.is_empty() {
        body["pin"] = json!(settings.pin);
    }
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err("TheTVDB busy: no turn within 20 s".into());
    }
    let response = host::fetch(&Request::post_json(&format!("{API}/login"), &body).with_header("User-Agent", AGENT))?;
    if !(200..300).contains(&response.status) {
        host::cache_put("login_refused", &response.status.to_string(), LOGIN_REFUSAL);
        return Err(format!("TheTVDB login: HTTP {}", response.status));
    }
    let token = parse::<Envelope<Login>>(&response.body)?.data.token;
    host::cache_put("token", &token, 25 * DAY);
    Ok(token)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_episode_order_is_the_default_one() {
        assert_eq!(episode_order("dvd"), "dvd");
        assert_eq!(episode_order("official"), "official");
        assert_eq!(episode_order("fr"), "default");
        assert_eq!(episode_order(""), "default");
    }
}
