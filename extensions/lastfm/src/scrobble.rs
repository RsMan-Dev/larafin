//! Playback as Last.fm hears it: a track is announced as it starts, and scrobbled when it stops if it counts.

use larafin_sdk::{LogLevel, host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{self, Failure, Settings};
use crate::jellyfin::{self, Item};
use crate::link::{self, Link};
use crate::queue;

/// The track playing for a user, and when it started (Unix seconds).
#[derive(Serialize, Deserialize)]
struct Playing {
    item: String,
    started: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Scrobble {
    pub artist: String,
    pub track: String,
    pub album: Option<String>,
    pub timestamp: u64,
}

fn playing_key(user: &str) -> String {
    format!("playing:{user}")
}

pub fn forget_playing(user: &str) {
    host::delete(&playing_key(user));
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether a track of `duration` seconds, heard for `listened` seconds, is scrobbled: over 30 seconds, and half of
/// it or four minutes heard.
pub fn counts(duration: u64, listened: u64) -> bool {
    duration > 30 && (listened * 2 >= duration || listened >= 240)
}

/// The track's artist and title, when both are known.
fn track_of(item: &Item) -> Option<(&str, &str)> {
    Some((item.artist()?, item.name.as_str())).filter(|(_, name)| !name.is_empty())
}

/// The form of `track.updateNowPlaying` or `track.scrobble` for a batch; the batch's entries are numbered.
pub fn params(batch: &[Scrobble]) -> Vec<(String, String)> {
    batch
        .iter()
        .enumerate()
        .flat_map(|(i, s)| {
            let mut pairs = vec![(format!("artist[{i}]"), s.artist.clone()), (format!("track[{i}]"), s.track.clone()), (format!("timestamp[{i}]"), s.timestamp.to_string())];
            if let Some(album) = &s.album {
                pairs.push((format!("album[{i}]"), album.clone()));
            }
            pairs
        })
        .collect()
}

/// The form of `track.updateNowPlaying`; the length is left out when unknown, since Last.fm reads 0 as a length.
pub fn now_playing(artist: &str, track: &str, album: Option<&str>, seconds: u64) -> Vec<(String, String)> {
    let mut pairs = vec![("artist".into(), artist.into()), ("track".into(), track.into())];
    if seconds > 0 {
        pairs.push(("duration".into(), seconds.to_string()));
    }
    if let Some(album) = album {
        pairs.push(("album".into(), album.into()));
    }
    pairs
}

/// The reasons Last.fm gave for ignoring scrobbles in its answer: an accepted one has an empty `ignoredMessage`.
pub fn ignored(answer: &Value) -> Vec<String> {
    let entries: Vec<&Value> = match &answer["scrobbles"]["scrobble"] {
        Value::Array(list) => list.iter().collect(),
        Value::Null => Vec::new(),
        one => vec![one],
    };
    entries.into_iter().filter_map(|s| s["ignoredMessage"]["#text"].as_str().filter(|t| !t.is_empty()).map(str::to_owned)).collect()
}

pub fn log_ignored(answer: &Value) {
    ignored(answer).iter().for_each(|reason| host::log(LogLevel::Warn, &format!("scrobble ignored: {reason}")));
}

/// A track starts: it is announced as now playing, and remembered for the scrobble at its stop.
pub fn started(settings: &Settings, link: &Link, user: &str, item_id: &str) -> Result<(), String> {
    let Some(item) = jellyfin::track(item_id)? else { return Ok(()) };
    let Some((artist, track)) = track_of(&item) else { return Ok(()) };
    let playing = Playing { item: item_id.into(), started: now() };
    host::set(&playing_key(user), &serde_json::to_vec(&playing).map_err(|e| e.to_string())?);
    let pairs = now_playing(artist, track, item.album.as_deref(), item.seconds());
    api::call(settings, "track.updateNowPlaying", pairs, Some(&link.key)).map_err(|e| link::failed(user, "now playing", e))?;
    Ok(())
}

/// A track stops at `position_ticks`: it is scrobbled, from when it started, if it counts; a failed send is queued.
pub fn stopped(settings: &Settings, link: &Link, user: &str, item_id: &str, position_ticks: u64) -> Result<(), String> {
    let Some(item) = jellyfin::track(item_id)? else { return Ok(()) };
    let Some((artist, track)) = track_of(&item) else { return Ok(()) };
    let listened = position_ticks / 10_000_000;
    let started = match host::get(&playing_key(user)).and_then(|b| serde_json::from_slice::<Playing>(&b).ok()) {
        Some(playing) if playing.item == item_id => playing.started,
        _ => now().saturating_sub(listened),
    };
    forget_playing(user);
    if !counts(item.seconds(), listened) {
        return Ok(());
    }
    let scrobble = Scrobble { artist: artist.into(), track: track.into(), album: item.album.clone(), timestamp: started };
    match api::call(settings, "track.scrobble", params(std::slice::from_ref(&scrobble)), Some(&link.key)) {
        Ok(answer) => {
            log_ignored(&answer);
            Ok(())
        }
        Err(Failure::Unreachable(e)) => {
            queue::push(user, scrobble);
            Err(e)
        }
        Err(e) => Err(link::failed(user, "scrobble", e)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_track_counts_over_30_seconds_heard_half_or_four_minutes() {
        assert!(!counts(30, 30));
        assert!(!counts(31, 15));
        assert!(counts(31, 16));
        assert!(!counts(600, 239));
        assert!(counts(600, 240));
        assert!(counts(600, 300));
        assert!(counts(1200, 240));
        assert!(!counts(1200, 0));
    }

    #[test]
    fn the_entries_of_a_batch_are_numbered() {
        let one = Scrobble { artist: "A".into(), track: "T".into(), album: Some("L".into()), timestamp: 5 };
        let two = Scrobble { album: None, timestamp: 6, ..one.clone() };
        let pairs = params(&[one, two]);
        let keys: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["artist[0]", "track[0]", "timestamp[0]", "album[0]", "artist[1]", "track[1]", "timestamp[1]"]);
        assert_eq!(pairs[2].1, "5");
    }

    #[test]
    fn a_now_playing_form_leaves_out_an_unknown_length() {
        let keys = |pairs: Vec<(String, String)>| pairs.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        assert_eq!(keys(now_playing("A", "T", None, 0)), ["artist", "track"]);
        assert_eq!(keys(now_playing("A", "T", Some("L"), 200)), ["artist", "track", "duration", "album"]);
        assert_eq!(now_playing("A", "T", None, 200)[2], ("duration".to_owned(), "200".to_owned()));
    }

    #[test]
    fn only_scrobbles_last_fm_ignored_are_reported() {
        let ignored_one = json!({"scrobbles":{"@attr":{"accepted":0,"ignored":1},"scrobble":{"ignoredMessage":{"code":"3","#text":"Timestamp too old"}}}});
        assert_eq!(ignored(&ignored_one), ["Timestamp too old"]);
        let accepted = json!({"scrobbles":{"@attr":{"accepted":1,"ignored":0},"scrobble":{"ignoredMessage":{"code":"0","#text":""}}}});
        assert!(ignored(&accepted).is_empty());
        let batch = json!({"scrobbles":{"scrobble":[{"ignoredMessage":{"code":"0","#text":""}},{"ignoredMessage":{"code":"5","#text":"Daily limit"}}]}});
        assert_eq!(ignored(&batch), ["Daily limit"]);
        assert!(ignored(&json!({"ok": 1})).is_empty());
    }

    #[test]
    fn a_track_needs_an_artist_and_a_title() {
        let titled = Item { name: "T".into(), artists: Some(vec!["A".into()]), ..Item::default() };
        assert_eq!(track_of(&titled), Some(("A", "T")));
        assert_eq!(track_of(&Item { name: String::new(), artists: Some(vec!["A".into()]), ..Item::default() }), None);
        assert_eq!(track_of(&Item { name: "T".into(), ..Item::default() }), None);
    }
}
