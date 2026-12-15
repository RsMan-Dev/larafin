//! The `loved` task: the tracks a user loved on Last.fm become favourites of the matching tracks in the library.

use std::collections::HashSet;

use larafin_sdk::{LogLevel, host};
use serde_json::Value;

use crate::api::{self, Settings};
use crate::jellyfin;
use crate::link::{self, Link};

/// How a track is matched: its artist and title, without regard to case or to spacing.
pub fn key(artist: &str, track: &str) -> (String, String) {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (norm(artist), norm(track))
}

pub fn run(settings: &Settings) -> Result<(), String> {
    for user in link::users() {
        let Some(link) = link::link(&user).filter(|l| l.import_loved) else { continue };
        if let Err(e) = sync_user(settings, &user, &link) {
            host::log(LogLevel::Warn, &format!("loved: {e}"));
        }
    }
    Ok(())
}

fn sync_user(settings: &Settings, user: &str, link: &Link) -> Result<(), String> {
    let loved = loved_tracks(settings, &link.name)?;
    for item in jellyfin::list(user, "IncludeItemTypes=Audio")? {
        let Some(artist) = item.artist() else { continue };
        if loved.contains(&key(artist, &item.name)) {
            if let Err(e) = jellyfin::favorite(user, &item.id) {
                host::log(LogLevel::Warn, &format!("favorite: {e}"));
            }
        }
    }
    Ok(())
}

/// Every track the Last.fm user loved, page by page.
fn loved_tracks(settings: &Settings, name: &str) -> Result<HashSet<(String, String)>, String> {
    let mut loved = HashSet::new();
    let mut page = 1;
    loop {
        let query = vec![("user".into(), name.into()), ("limit".into(), "200".into()), ("page".into(), page.to_string())];
        let answer = api::call(settings, "user.getLovedTracks", query, None)?;
        for track in tracks(&answer["lovedtracks"]["track"]) {
            loved.insert(key(track["artist"]["name"].as_str().unwrap_or_default(), track["name"].as_str().unwrap_or_default()));
        }
        let total = answer["lovedtracks"]["@attr"]["totalPages"].as_str().and_then(|p| p.parse::<u32>().ok()).unwrap_or(1);
        if page >= total {
            return Ok(loved);
        }
        page += 1;
    }
}

/// The track entries of a page: Last.fm sends a single entry as an object, not a list.
fn tracks(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(list) => list.iter().collect(),
        Value::Object(_) => vec![value],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tracks_match_without_regard_to_case_or_spacing() {
        assert_eq!(key("The  Beatles ", "Hey   Jude"), key("the beatles", "hey jude"));
        assert_ne!(key("The Beatles", "Hey Jude"), key("The Beatles", "Let It Be"));
    }

    #[test]
    fn a_single_loved_track_is_read_as_one() {
        let page = json!({ "track": { "name": "Hey Jude", "artist": { "name": "The Beatles" } } });
        assert_eq!(tracks(&page["track"]).len(), 1);
        let list = json!({ "track": [{ "name": "A" }, { "name": "B" }] });
        assert_eq!(tracks(&list["track"]).len(), 2);
        assert!(tracks(&Value::Null).is_empty());
    }
}
