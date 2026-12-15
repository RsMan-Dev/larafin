//! Playback as ListenBrainz hears it: a track is announced as it starts, and listened to when it stops if it counts.

use larafin_sdk::host;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{self, Failure};
use crate::jellyfin::{self, Item};
use crate::link::Link;
use crate::queue;

/// The track playing for a user, and when it started (Unix seconds).
#[derive(Serialize, Deserialize)]
struct Playing {
    item: String,
    started: u64,
}

/// A track as ListenBrainz takes it; `info` is the `additional_info` of its metadata.
#[derive(Serialize, Deserialize, Clone)]
pub struct Listen {
    pub artist: String,
    pub track: String,
    pub release: Option<String>,
    pub info: Value,
    pub listened_at: u64,
}

impl Listen {
    /// The listen of an audio item from `listened_at`, when it has an artist and a title.
    pub fn of(item: &Item, listened_at: u64) -> Option<Listen> {
        if item.kind != "Audio" || item.name.is_empty() {
            return None;
        }
        let artist = item.artist()?.to_owned();
        let mut info = json!({ "media_player": "larafin", "submission_client": "larafin" });
        if let Some(ticks) = item.run_time_ticks {
            info["duration_ms"] = json!(ticks / 10_000);
        }
        // Picard's MUSICBRAINZ_TRACKID, which Jellyfin keeps as MusicBrainzTrack, is the recording.
        if let Some(id) = item.provider_ids.get("MusicBrainzRecording").or(item.provider_ids.get("MusicBrainzTrack")) {
            info["recording_mbid"] = json!(id);
        }
        if let Some(id) = item.provider_ids.get("MusicBrainzAlbum") {
            info["release_mbid"] = json!(id);
        }
        if let Some(id) = item.provider_ids.get("MusicBrainzArtist") {
            info["artist_mbids"] = json!([id]);
        }
        Some(Listen { artist, track: item.name.clone(), release: item.album.clone(), info, listened_at })
    }
}

/// One entry of `submit-listens`: a listen carries its time, a playing-now announcement does not.
pub fn entry(listen: &Listen, timed: bool) -> Value {
    let mut metadata = json!({ "artist_name": listen.artist, "track_name": listen.track, "additional_info": listen.info });
    if let Some(release) = &listen.release {
        metadata["release_name"] = json!(release);
    }
    let mut entry = json!({ "track_metadata": metadata });
    if timed {
        entry["listened_at"] = json!(listen.listened_at);
    }
    entry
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

/// Whether a track of `duration` seconds, heard for `listened` seconds, is listened to: over 30 seconds, and half of
/// it or four minutes heard.
pub fn counts(duration: u64, listened: u64) -> bool {
    duration > 30 && (listened * 2 >= duration || listened >= 240)
}

/// A track starts: it is announced as now playing, and remembered for the listen at its stop.
pub fn started(link: &Link, user: &str, item_id: &str) -> Result<(), Failure> {
    let Some(item) = jellyfin::track(item_id)? else { return Ok(()) };
    let Some(listen) = Listen::of(&item, now()) else { return Ok(()) };
    let playing = Playing { item: item_id.into(), started: listen.listened_at };
    host::set(&playing_key(user), &serde_json::to_vec(&playing).unwrap_or_default());
    api::submit(&link.token, "playing_now", vec![entry(&listen, false)])
}

/// A track stops at `position_ticks`: it is listened to, from when it started, if it counts; a failed send is queued.
pub fn stopped(link: &Link, user: &str, item_id: &str, position_ticks: u64) -> Result<(), Failure> {
    let Some(item) = jellyfin::track(item_id)? else {
        forget_playing(user);
        return Ok(());
    };
    let listened = position_ticks / 10_000_000;
    let started = match host::get(&playing_key(user)).and_then(|b| serde_json::from_slice::<Playing>(&b).ok()) {
        Some(playing) if playing.item == item_id => playing.started,
        _ => now().saturating_sub(listened),
    };
    forget_playing(user);
    if !counts(item.seconds(), listened) {
        return Ok(());
    }
    let Some(listen) = Listen::of(&item, started) else { return Ok(()) };
    match api::submit(&link.token, "single", vec![entry(&listen, true)]) {
        Err(Failure::Retry(e)) => {
            queue::push(user, listen);
            Err(Failure::Retry(e))
        }
        sent => sent,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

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
    fn a_playing_announcement_has_no_time_and_carries_the_ids() {
        let ids = HashMap::from([("MusicBrainzRecording".to_owned(), "r1".to_owned()), ("MusicBrainzArtist".to_owned(), "a1".to_owned())]);
        let item = Item { kind: "Audio".into(), name: "T".into(), artists: Some(vec!["A".into()]), run_time_ticks: Some(2_000_000_000), provider_ids: ids, ..Item::default() };
        let listen = Listen::of(&item, 5).unwrap();
        let playing = entry(&listen, false);
        assert!(playing.get("listened_at").is_none());
        assert_eq!(playing["track_metadata"]["track_name"], "T");
        assert_eq!(playing["track_metadata"]["additional_info"]["duration_ms"], 200_000);
        assert_eq!(playing["track_metadata"]["additional_info"]["recording_mbid"], "r1");
        assert_eq!(playing["track_metadata"]["additional_info"]["artist_mbids"], json!(["a1"]));
        assert!(playing["track_metadata"]["additional_info"].get("release_mbid").is_none());
        assert!(playing["track_metadata"].get("release_name").is_none());
        assert_eq!(entry(&listen, true)["listened_at"], 5);
    }

    #[test]
    fn only_audio_with_an_artist_and_a_title_is_listened_to() {
        let audio = |kind: &str, name: &str, artists: Option<Vec<String>>| Item { kind: kind.into(), name: name.into(), artists, ..Item::default() };
        let one = Some(vec!["A".to_owned()]);
        assert!(Listen::of(&audio("Audio", "T", one.clone()), 0).is_some());
        assert!(Listen::of(&audio("Movie", "T", one.clone()), 0).is_none());
        assert!(Listen::of(&audio("Audio", "", one), 0).is_none());
        assert!(Listen::of(&audio("Audio", "T", None), 0).is_none());
    }
}
