//! larafin's API as the lists use it: the library's movies and series, and the collections.

use std::collections::{BTreeMap, BTreeSet};

use larafin_sdk::{Request, encode, host};
use serde::Deserialize;

use crate::api::{Ids, Kind};

/// Items per request while listing.
const PAGE: usize = 500;

pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub ids: Ids,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Raw {
    id: String,
    #[serde(rename = "Type")]
    kind: String,
    #[serde(default)]
    provider_ids: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Raw>,
    total_record_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    id: String,
}

/// Every item of `query`, a page at a time.
fn raw_items(query: &str) -> Result<Vec<Raw>, String> {
    let mut all = Vec::new();
    loop {
        let path = format!("/Items?{query}&StartIndex={}&Limit={PAGE}", all.len());
        let page: Page = host::api(&Request::get(&path))?.parse()?;
        let count = page.items.len();
        all.extend(page.items);
        if count == 0 || all.len() >= page.total_record_count {
            return Ok(all);
        }
    }
}

fn item(raw: Raw) -> Option<Item> {
    let kind = match raw.kind.as_str() {
        "Movie" => Kind::Movie,
        "Series" => Kind::Show,
        _ => return None,
    };
    let provider = |name: &str| raw.provider_ids.get(name).filter(|v| !v.is_empty()).cloned();
    Some(Item { ids: Ids { tmdb: provider("Tmdb"), imdb: provider("Imdb"), tvdb: provider("Tvdb") }, kind, id: raw.id })
}

/// The movies and series of the library, with their provider ids.
pub fn library() -> Result<Vec<Item>, String> {
    Ok(raw_items("Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds")?.into_iter().filter_map(item).collect())
}

/// The ids of the items a collection holds now, whoever put them there.
pub fn members(collection: &str) -> Result<BTreeSet<String>, String> {
    Ok(raw_items(&format!("ParentId={collection}&Recursive=true"))?.into_iter().map(|i| i.id).collect())
}

/// Whether the collection still exists: a collection an administrator deleted is not found.
pub fn exists(id: &str) -> Result<bool, String> {
    match host::api(&Request::get(&format!("/Items/{id}")))?.status {
        200..=299 => Ok(true),
        404 => Ok(false),
        status => Err(format!("HTTP {status} for a collection")),
    }
}

pub fn create(name: &str) -> Result<String, String> {
    let created: Created = send("POST", &format!("/Collections?name={}", encode(name)))?.parse()?;
    Ok(created.id)
}

pub fn add(collection: &str, items: &[String]) -> Result<(), String> {
    send_ok("POST", &format!("/Collections/{collection}/Items?ids={}", items.join(",")))
}

pub fn remove(collection: &str, items: &[String]) -> Result<(), String> {
    send_ok("DELETE", &format!("/Collections/{collection}/Items?ids={}", items.join(",")))
}

fn send(method: &str, path: &str) -> Result<larafin_sdk::Response, String> {
    let mut request = Request::get(path);
    request.method = method.into();
    let answer = host::api(&request)?;
    if (200..300).contains(&answer.status) { Ok(answer) } else { Err(format!("HTTP {} for {}", answer.status, request.path)) }
}

fn send_ok(method: &str, path: &str) -> Result<(), String> {
    send(method, path).map(|_| ())
}
