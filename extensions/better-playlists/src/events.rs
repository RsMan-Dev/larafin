//! Takes what the user has played out of their special playlists.

use larafin_sdk::host;
use serde_json::json;

use crate::jellyfin::{self, Item};
use crate::store;

/// Whether the event's reason says the item was played. The host sends it as JSON text, `"PlaybackFinished"`.
pub fn played_reason(data: &str) -> bool {
    let reason: String = serde_json::from_str(data).unwrap_or_else(|_| data.to_owned());
    matches!(reason.as_str(), "PlaybackFinished" | "TogglePlayed" | "UpdateUserData")
}

/// The item's season, series and album ids, those present.
fn parents(item: &Item) -> Vec<String> {
    [&item.season_id, &item.series_id, &item.album_id].into_iter().flatten().cloned().collect()
}

/// Takes the played item, and its played season, series and album, out of the user's lists; each list touched is pushed to the
/// user's web clients, even when a later step fails.
pub fn played(user: &str, item: &str) -> Result<(), String> {
    let lists = store::lists(user);
    if lists.is_empty() || !jellyfin::is_id(item) {
        return Ok(());
    }
    let mut touched = Vec::new();
    let result = take_out(user, item, &lists, &mut touched);
    for list in &touched {
        host::notify(Some(user), &json!({ "changed": list }).to_string());
    }
    result
}

fn take_out(user: &str, id: &str, lists: &[String], touched: &mut Vec<String>) -> Result<(), String> {
    let root = jellyfin::item(user, id)?;
    if !root.played() {
        return Ok(());
    }
    take_from(user, id, lists, touched)?;
    for parent in parents(&root) {
        if jellyfin::item(user, &parent)?.played() {
            take_from(user, &parent, lists, touched)?;
        }
    }
    Ok(())
}

/// Removes the item's entries from the lists it is in.
fn take_from(user: &str, id: &str, lists: &[String], touched: &mut Vec<String>) -> Result<(), String> {
    let memberships = jellyfin::memberships(user, id)?;
    for list in lists {
        let entries: Vec<String> = memberships.iter().filter(|m| &m.id == list).map(|m| m.playlist_item_id.clone()).collect();
        if entries.is_empty() {
            continue;
        }
        jellyfin::remove(user, list, &entries)?;
        if !touched.contains(list) {
            touched.push(list.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parents, played_reason};
    use crate::jellyfin::Item;
    use larafin_sdk::Response;

    #[test]
    fn only_the_played_reasons_count() {
        assert!(played_reason("\"PlaybackFinished\""));
        assert!(played_reason("\"TogglePlayed\""));
        assert!(played_reason("\"UpdateUserData\""));
        assert!(played_reason("UpdateUserData"));
        assert!(!played_reason("\"PlaybackProgress\""));
        assert!(!played_reason("\"UpdateUserRating\""));
        assert!(!played_reason(""));
    }

    #[test]
    fn parents_are_the_ids_present() {
        let json = br#"{"SeriesId":"s","AlbumId":"a"}"#;
        let item: Item = Response::new(200, "application/json", json.to_vec()).parse().unwrap();
        assert_eq!(parents(&item), vec!["s".to_owned(), "a".to_owned()]);
    }
}
