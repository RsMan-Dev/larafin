use larafin_sdk::{LogLevel, Request, encode, host};

use crate::model::{self, Answer};
use crate::{Brief, Settings};

const API: &str = "https://www.omdbapi.com/";
const WEEK: u32 = 7 * 24 * 3600;
const DAY: u32 = 24 * 3600;
const HOUR: u32 = 3600;
/// OMDb's documented limit for a free key: 1000 calls a day; each call waits its turn under it.
const CALLS_PER_DAY: u32 = 1000;

/// OMDb's answer for the item: by its IMDb id (kept a week), else by its title when that matches exactly. Nothing found is kept a day.
pub fn lookup(settings: &Settings, item: &Brief) -> Result<Option<Answer>, String> {
    let imdb = item.provider_ids.get("Imdb").filter(|id| !id.is_empty());
    let plot = if settings.fill_overview { "full" } else { "short" };
    let key = match imdb {
        Some(id) => format!("imdb:{id}:{plot}"),
        None => format!("title:{}:{}:{}", item.kind, item.production_year.map(|year| year.to_string()).unwrap_or_default(), item.name),
    };
    if let Some(body) = host::cache_get(&key) {
        return model::parse(body.as_bytes()).map(Some);
    }
    if host::cache_get(&format!("miss:{key}")).is_some() {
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
    if imdb.is_none() {
        store(&key, &body, WEEK);
    }
    if let Some(id) = &answer.imdb_id {
        store(&format!("imdb:{id}:{plot}"), &body, WEEK);
    }
    Ok(Some(answer))
}

/// Notes that the lookup found nothing; not while paused, which says nothing about the item.
fn missing(key: &str) {
    if host::cache_get("backoff").is_none() {
        host::cache_put(&format!("miss:{key}"), "", DAY);
    }
}

/// The body of OMDb's answer when it found the title; none when it found nothing, or while paused after a refusal.
fn call(settings: &Settings, query: &str) -> Result<Option<Vec<u8>>, String> {
    if host::cache_get("backoff").is_some() {
        return Ok(None);
    }
    if !host::wait_turn("day", CALLS_PER_DAY, DAY, 0) {
        return Err("OMDb daily limit reached".into());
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
        host::cache_put("backoff", "", HOUR);
        return Ok(None);
    }
    if !(200..300).contains(&response.status) {
        return Err(format!("HTTP {}", response.status));
    }
    Ok((answer.response == "True").then_some(response.body))
}

/// Keeps `body` under `key` when it is text; another body is asked again next time.
fn store(key: &str, body: &[u8], seconds: u32) {
    if let Ok(text) = std::str::from_utf8(body) {
        host::cache_put(key, text, seconds);
    }
}
