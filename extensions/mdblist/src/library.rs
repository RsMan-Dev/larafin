//! larafin's API as the lists use it: the library's movies and series, and the collections.

use std::collections::{BTreeMap, BTreeSet};

use larafin_sdk::{Request, encode, host};
use serde::Deserialize;
use serde_json::Value;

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

/// The collection as larafin answers it; none when an administrator deleted it.
pub fn collection(id: &str) -> Result<Option<Value>, String> {
    let answer = host::api(&Request::get(&format!("/Items/{id}")))?;
    match answer.status {
        200..=299 => Ok(Some(answer.parse()?)),
        404 => Ok(None),
        status => Err(format!("HTTP {status} for a collection")),
    }
}

/// Gives the collection its list's name, sending back the item as larafin gave it so its other fields stay.
pub fn rename(id: &str, item: &Value, name: &str) -> Result<(), String> {
    let Some(body) = renamed(item, name) else { return Ok(()) };
    let answer = host::api(&Request::post_json(&format!("/Items/{id}"), &body))?;
    if (200..300).contains(&answer.status) { Ok(()) } else { Err(format!("HTTP {} renaming a collection", answer.status)) }
}

/// The item to send under a new name, none when it already has that name. Its people are left out: larafin
/// replaces the people of an item that sends them.
fn renamed(item: &Value, name: &str) -> Option<Value> {
    if item["Name"].as_str() == Some(name) {
        return None;
    }
    let mut body = item.clone();
    let object = body.as_object_mut()?;
    object.remove("People");
    object.insert("Name".into(), name.into());
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_renamed_collection_keeps_its_other_fields() {
        let item = json!({"Id": "1", "Name": "Old", "Overview": "kept", "People": []});
        let body = renamed(&item, "New").unwrap();
        assert_eq!(body["Name"], "New");
        assert_eq!(body["Overview"], "kept");
        assert!(body.get("People").is_none());
        assert!(renamed(&item, "Old").is_none());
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
