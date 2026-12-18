//! larafin's API as the special playlists use it.

use larafin_sdk::{Request, host};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

use crate::store::Kind;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Playlist {
    pub name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct UserData {
    #[serde(default)]
    played: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    #[serde(default)]
    user_data: UserData,
    pub season_id: Option<String>,
    pub series_id: Option<String>,
    pub album_id: Option<String>,
}

impl Item {
    pub fn played(&self) -> bool {
        self.user_data.played
    }
}

/// One playlist an item is in: the playlist's id and the item's entry in it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Membership {
    pub id: String,
    pub playlist_item_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page<T> {
    items: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    id: String,
}

/// Whether `text` is a Jellyfin id: 32 hex digits, safe in a path or a query.
pub fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

/// The playlist, or none when it is gone (a 404); other failures are errors. `/Playlists/{id}` has no name, the item has.
pub fn playlist(user: &str, id: &str) -> Result<Option<Playlist>, String> {
    let response = host::api(&Request::get(&format!("/Items/{id}?userId={user}")))?;
    match response.status {
        200..=299 => response.parse().map(Some),
        404 => Ok(None),
        status => Err(format!("HTTP {status}")),
    }
}

/// A new playlist of the user's, named as the list kind's title in the request's language.
pub fn create(user: &str, kind: Kind, name: &str) -> Result<String, String> {
    let body = json!({ "Name": name, "UserId": user, "MediaType": kind.media(), "IsPublic": false });
    let created: Created = host::api(&Request::post_json("/Playlists", &body))?.parse()?;
    Ok(created.id)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
struct Display {
    #[serde(default)]
    custom_prefs: std::collections::HashMap<String, Option<String>>,
}

/// The watch-later playlist the core used to keep in the user's display preferences, if any.
pub fn legacy(user: &str) -> Option<String> {
    let display: Display = get(&format!("/DisplayPreferences/usersettings?client=emby&userId={user}")).ok()?;
    display.custom_prefs.get("watchLaterPlaylist").cloned().flatten().filter(|id| is_id(id))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Named {
    id: String,
    name: String,
}

/// The id of the user's playlist named exactly `name`, the oldest first.
pub fn named(user: &str, name: &str) -> Option<String> {
    let page: Page<Named> = get(&format!("/Items?IncludeItemTypes=Playlist&Recursive=true&SortBy=DateCreated&userId={user}")).ok()?;
    page.items.into_iter().find(|p| p.name == name).map(|p| p.id).filter(|id| is_id(id))
}

pub fn add(user: &str, playlist: &str, items: &[String]) -> Result<(), String> {
    ok(send("POST", &format!("/Playlists/{playlist}/Items?ids={}&userId={user}", items.join(",")))?)
}

pub fn remove(user: &str, playlist: &str, entries: &[String]) -> Result<(), String> {
    ok(send("DELETE", &format!("/Playlists/{playlist}/Items?entryIds={}&userId={user}", entries.join(",")))?)
}

/// The playlists an item is in, for the user.
pub fn memberships(user: &str, item: &str) -> Result<Vec<Membership>, String> {
    let page: Page<Membership> = get(&format!("/Items/{item}/Playlists?userId={user}"))?;
    Ok(page.items)
}

pub fn item(user: &str, id: &str) -> Result<Item, String> {
    get(&format!("/Items/{id}?userId={user}"))
}

fn send(method: &str, path: &str) -> Result<u16, String> {
    let mut request = Request::get(path);
    request.method = method.into();
    Ok(host::api(&request)?.status)
}

fn ok(status: u16) -> Result<(), String> {
    if (200..300).contains(&status) { Ok(()) } else { Err(format!("HTTP {status}")) }
}

#[cfg(test)]
mod tests {
    use larafin_sdk::Response;

    use super::*;

    fn body<T: DeserializeOwned>(json: &str) -> Result<T, String> {
        Response::new(200, "application/json", json.as_bytes().to_vec()).parse()
    }

    #[test]
    fn ids_are_32_hex_digits() {
        assert!(is_id("0123456789abcdefABCDEF0123456789"));
        assert!(!is_id("0123456789abcdef0123456789abcde"));
        assert!(!is_id("0123456789abcdef0123456789abcdeg"));
        assert!(!is_id("../../../etc/passwd/0123456789ab"));
    }

    #[test]
    fn an_item_tells_if_played_and_its_parents() {
        let item: Item = body(r#"{"UserData":{"Played":true},"SeasonId":"a","SeriesId":"b"}"#).unwrap();
        assert!(item.played());
        assert_eq!(item.season_id.as_deref(), Some("a"));
        assert_eq!(item.album_id, None);
        let bare: Item = body("{}").unwrap();
        assert!(!bare.played());
    }

    #[test]
    fn memberships_read_the_playlist_and_entry_ids() {
        let page: Page<Membership> = body(r#"{"Items":[{"Id":"p1","PlaylistItemId":"e1"}],"TotalRecordCount":1}"#).unwrap();
        assert_eq!((page.items[0].id.as_str(), page.items[0].playlist_item_id.as_str()), ("p1", "e1"));
    }
}
