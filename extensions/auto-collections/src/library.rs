//! larafin's API as the rules use it: the library's movies and series, and the collections.

use std::collections::BTreeSet;

use larafin_sdk::{Request, encode, host};
use serde::Deserialize;

/// The fields the rules read; the library is listed this many items at a time.
const FIELDS: &str = "Tags,Genres,Studios,People,OfficialRating,ProviderIds,ProductionYear,CommunityRating";
const PAGE: usize = 500;

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub production_year: Option<f64>,
    pub community_rating: Option<f64>,
    pub official_rating: Option<String>,
    pub tags: Vec<String>,
    pub genres: Vec<String>,
    pub studios: Vec<Named>,
    pub people: Vec<Person>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Named {
    pub name: String,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Person {
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Item>,
    total_record_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    id: String,
}

/// Every movie and series of the library, filtered by the rules rather than by larafin.
pub fn library() -> Result<Vec<Item>, String> {
    items(&format!("Recursive=true&IncludeItemTypes=Movie,Series&Fields={FIELDS}&SortBy=SortName"))
}

/// The ids of the items a collection holds now, whoever put them there.
pub fn members(collection: &str) -> Result<BTreeSet<String>, String> {
    Ok(items(&format!("ParentId={collection}&Recursive=true"))?.into_iter().map(|i| i.id).collect())
}

/// Every item of `query`, a page at a time.
fn items(query: &str) -> Result<Vec<Item>, String> {
    let mut all: Vec<Item> = Vec::new();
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
