//! larafin's API as the lists use it: a user's library, and their playlists.

use larafin_sdk::{Request, host};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

use crate::filter::Candidate;
use crate::rules::Media;

const PAGE: usize = 200;
const FIELDS: &str = "Genres,Tags,Studios,Artists,Album,OfficialRating,ProductionYear,CommunityRating,DateCreated,RunTimeTicks";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page<T> {
    items: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    id: String,
    playlist_item_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    id: String,
}

fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

/// Every page of `path`, its `{start}` and `{limit}` filled in turn.
fn pages<T: DeserializeOwned>(path: &str) -> Result<Vec<T>, String> {
    let mut all = Vec::new();
    loop {
        let page: Page<T> = get(&path.replace("{start}", &all.len().to_string()).replace("{limit}", &PAGE.to_string()))?;
        let full = page.items.len() == PAGE;
        all.extend(page.items);
        if !full {
            return Ok(all);
        }
    }
}

/// The user's library items of one media type.
pub fn items(user: &str, media: Media) -> Result<Vec<Candidate>, String> {
    pages(&format!("/Users/{user}/Items?Recursive=true&IncludeItemTypes={media:?}&Fields={FIELDS}&SortBy=SortName&StartIndex={{start}}&Limit={{limit}}"))
}

/// Whether the playlist still exists for its user: a playlist the user deleted is not found.
pub fn exists(user: &str, playlist: &str) -> Result<bool, String> {
    match host::api(&Request::get(&format!("/Playlists/{playlist}/Items?userId={user}&limit=1")))?.status {
        200..=299 => Ok(true),
        404 => Ok(false),
        status => Err(format!("HTTP {status}")),
    }
}

/// A playlist owned by the user, created as the user's.
pub fn create(user: &str, name: &str) -> Result<String, String> {
    let created: Created = host::api(&Request::post_json("/Playlists", &json!({ "Name": name, "UserId": user })))?.parse()?;
    Ok(created.id)
}

/// The playlist's entries as (item id, entry id), in order.
pub fn entries(user: &str, playlist: &str) -> Result<Vec<(String, String)>, String> {
    let entries: Vec<Entry> = pages(&format!("/Playlists/{playlist}/Items?userId={user}&startIndex={{start}}&limit={{limit}}"))?;
    Ok(entries.into_iter().map(|e| (e.id, e.playlist_item_id)).collect())
}

pub fn add(user: &str, playlist: &str, items: &[String]) -> Result<(), String> {
    ok(send("POST", &format!("/Playlists/{playlist}/Items?userId={user}&ids={}", items.join(",")))?)
}

pub fn remove(user: &str, playlist: &str, entries: &[String]) -> Result<(), String> {
    ok(send("DELETE", &format!("/Playlists/{playlist}/Items?userId={user}&entryIds={}", entries.join(",")))?)
}

fn send(method: &str, path: &str) -> Result<u16, String> {
    let mut request = Request::get(path);
    request.method = method.into();
    Ok(host::api(&request)?.status)
}

fn ok(status: u16) -> Result<(), String> {
    if (200..300).contains(&status) { Ok(()) } else { Err(format!("HTTP {status}")) }
}
