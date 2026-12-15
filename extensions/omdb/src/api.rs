use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{LogLevel, Request, encode, host};

use crate::model::{self, Answer};
use crate::{Brief, Settings};

const API: &str = "https://www.omdbapi.com/";
const WEEK: u64 = 7 * 24 * 3600;
const DAY: u64 = 24 * 3600;
const HOUR: u64 = 3600;

/// OMDb's answer for the item: by its IMDb id (kept a week), else by its title when that matches exactly. Nothing found is kept a day.
pub fn lookup(settings: &Settings, item: &Brief) -> Result<Option<Answer>, String> {
    let imdb = item.provider_ids.get("Imdb").filter(|id| !id.is_empty());
    let plot = if settings.fill_overview { "full" } else { "short" };
    let key = match imdb {
        Some(id) => format!("imdb:{id}:{plot}"),
        None => format!("title:{}:{}:{}", item.kind, item.production_year.map(|year| year.to_string()).unwrap_or_default(), item.name),
    };
    if let Some(body) = fresh(&key, WEEK) {
        return model::parse(&body).map(Some);
    }
    if fresh(&format!("miss:{key}"), DAY).is_some() {
        return Ok(None);
    }
    let query = match imdb {
        Some(id) => format!("i={}", encode(id)),
        None => {
            let year = item.production_year.map(|year| format!("&y={year}")).unwrap_or_default();
            let kind = if item.kind == "Series" { "series" } else { "movie" };
            format!("t={}{year}&type={kind}", encode(&item.name))
        }
    };
    let Some(body) = call(settings, &format!("{query}&plot={plot}"))? else {
        missing(&key);
        return Ok(None);
    };
    let answer = model::parse(&body)?;
    if imdb.is_none() && !model::same_title(answer.title.as_deref(), &item.name) {
        missing(&key);
        return Ok(None);
    }
    if let Some(id) = &answer.imdb_id {
        host::set(&format!("imdb:{id}:{plot}"), &stored(&body));
    }
    Ok(Some(answer))
}

/// Notes that the lookup found nothing; not while paused, which says nothing about the item.
fn missing(key: &str) {
    if fresh("backoff", HOUR).is_none() {
        host::set(&format!("miss:{key}"), &stored(&[]));
    }
}

/// The body of OMDb's answer when it found the title; none when it found nothing, or while paused after a refusal.
fn call(settings: &Settings, query: &str) -> Result<Option<Vec<u8>>, String> {
    if fresh("backoff", HOUR).is_some() {
        return Ok(None);
    }
    let url = format!("{API}?apikey={}&{query}", encode(&settings.api_key));
    let response = host::fetch(&Request::get(&url)).map_err(|_| "OMDb unreachable".to_owned())?;
    let answer = model::parse(&response.body).unwrap_or_default();
    let refusal = if response.status == 401 {
        Some("invalid API key")
    } else if answer.error.as_deref() == Some("Request limit reached!") {
        Some("daily limit reached")
    } else {
        None
    };
    if let Some(reason) = refusal {
        host::log(LogLevel::Warn, &format!("OMDb refused the request ({reason}): paused for an hour"));
        host::set("backoff", &stored(&[]));
        return Ok(None);
    }
    if !(200..300).contains(&response.status) {
        return Err(format!("HTTP {}", response.status));
    }
    Ok((answer.response == "True").then_some(response.body))
}

/// The body with the time it was stored in front, for `fresh`.
fn stored(body: &[u8]) -> Vec<u8> {
    let mut value = now().to_le_bytes().to_vec();
    value.extend_from_slice(body);
    value
}

/// The body stored under `key` when it is younger than `ttl` seconds.
fn fresh(key: &str, ttl: u64) -> Option<Vec<u8>> {
    let value = host::get(key)?;
    let (at, body) = value.split_at_checked(8)?;
    let at = u64::from_le_bytes(at.try_into().ok()?);
    (now().saturating_sub(at) < ttl).then(|| body.to_vec())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}
