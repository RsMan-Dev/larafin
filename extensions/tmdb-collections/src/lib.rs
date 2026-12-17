//! Groups the library's movies of a TMDB collection (a saga) into a larafin collection, once a day.
//! Only ever adds: a movie removed by hand stays out, and a collection deleted by hand is not made again.

mod plan;
mod tmdb;

use std::collections::BTreeMap;

use larafin_sdk::{Extension, LogLevel, Request, Response, encode, host, serde_json, settings};
use serde::Deserialize;

use plan::Collection;
use tmdb::Tmdb;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    tmdb_key: String,
    min_movies: f64,
    language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { tmdb_key: String::new(), min_movies: 2.0, language: "en-US".into() }
    }
}

/// Library movies are listed this many at a time.
const PAGE: u64 = 200;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Item>,
    total_record_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    id: String,
    #[serde(default)]
    provider_ids: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    id: String,
}

/// Every library movie with a TMDB id, as (item id, TMDB id).
fn movies() -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let path = format!("/Items?IncludeItemTypes=Movie&Recursive=true&Fields=ProviderIds&StartIndex={start}&Limit={PAGE}");
        let page: Page = call(&Request::get(&path))?.parse()?;
        let (count, total) = (page.items.len() as u64, page.total_record_count);
        out.extend(page.items.into_iter().filter_map(|i| {
            let tmdb = i.provider_ids.get("Tmdb").filter(|t| !t.is_empty())?.clone();
            Some((i.id, tmdb))
        }));
        start += count;
        if count == 0 || start >= total {
            return Ok(out);
        }
    }
}

fn post(url: &str) -> Request {
    let mut request = Request::get(url);
    request.method = "POST".into();
    request
}

/// The answer of a larafin API call, when it succeeded.
fn call(request: &Request) -> Result<Response, String> {
    let answer = host::api(request)?;
    if (200..300).contains(&answer.status) {
        Ok(answer)
    } else {
        Err(format!("larafin answered {} to {}", answer.status, request.path))
    }
}

fn exists(id: &str) -> Result<bool, String> {
    match host::api(&Request::get(&format!("/Items/{id}")))?.status {
        200..=299 => Ok(true),
        404 => Ok(false),
        status => Err(format!("larafin answered {status} for a collection")),
    }
}

fn stored<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok())
}

/// Creates the collection, or adds its members the sync has not added yet.
fn sync_collection(collection: &Collection, members: &[String]) -> Result<(), String> {
    let ignored = format!("ignored:{}", collection.id);
    if host::get(&ignored).is_some() {
        return Ok(());
    }
    let link = format!("collection:{}", collection.id);
    let added_key = format!("added:{}", collection.id);
    let added: Vec<String> = stored(&added_key).unwrap_or_default();
    let todo = plan::missing(members, &added);
    if todo.is_empty() {
        return Ok(());
    }
    let ids = todo.join(",");
    match host::get(&link) {
        Some(bytes) => {
            let id = String::from_utf8_lossy(&bytes).into_owned();
            if !exists(&id)? {
                host::set(&ignored, b"1");
                return Ok(());
            }
            call(&post(&format!("/Collections/{id}/Items?Ids={ids}")))?;
        }
        None => {
            let name = encode(&collection.name);
            let created: Created = call(&post(&format!("/Collections?Name={name}&Ids={ids}")))?.parse()?;
            host::set(&link, created.id.as_bytes());
        }
    }
    host::set(&added_key, &serde_json::to_vec(&[added, todo].concat()).unwrap_or_default());
    Ok(())
}

fn sync() -> Result<(), String> {
    let s: Settings = settings()?;
    if s.tmdb_key.trim().is_empty() {
        return Err("no TMDB key in the settings".into());
    }
    let tmdb = Tmdb::new(&s.tmdb_key, &s.language);
    let movies = movies()?;
    let mut found: Vec<(String, String, Collection)> = Vec::new();
    let mut failed = 0;
    for (i, (item, movie)) in movies.iter().enumerate() {
        host::progress(i as f64 * 100.0 / movies.len() as f64);
        match tmdb.collection(movie) {
            Ok(Some(collection)) => found.push((item.clone(), movie.clone(), collection)),
            Ok(None) => {}
            Err(e) if e == tmdb::STOP => return Err(e),
            Err(e) => {
                host::log(LogLevel::Warn, &format!("tmdb-collections: {movie}: {e}"));
                failed += 1;
            }
        }
    }
    for (collection, members) in plan::group(&found, s.min_movies) {
        sync_collection(&collection, &members)?;
    }
    host::progress(100.0);
    if failed > 0 {
        return Err(format!("{failed} collections failed"));
    }
    Ok(())
}

struct Collections;

impl Extension for Collections {
    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "sync" => sync(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Collections);
