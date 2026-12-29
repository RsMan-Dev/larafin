//! What a session reports of itself: what its client can do, its playback state, and the queue it plays.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a client reported it can do (`POST /Sessions/Capabilities`), kept per session.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Serialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct Capabilities {
    pub playable_media_types: Vec<String>,
    pub supported_commands: Vec<String>,
    pub supports_media_control: bool,
    pub supports_persistent_identifier: bool,
    // The reported DeviceProfile, kept as sent: PlaybackInfo plays a client's device by it when the request has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<Value>,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self { playable_media_types: Vec::new(), supported_commands: Vec::new(), supports_media_control: false, supports_persistent_identifier: true, device_profile: None }
    }
}

/// Jellyfin's `PlayerStateInfo`: what a playback report says, and what `/Sessions` shows of it.
#[derive(Serialize, Deserialize, Clone, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_ticks: Option<i64>,
    pub can_seek: bool,
    pub is_paused: bool,
    pub is_muted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_stream_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_stream_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_method: Option<String>,
    pub repeat_mode: String,
    pub playback_order: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_stream_id: Option<String>,
}

/// One entry of a session's queue: the item, and its PlaylistItemId in the playlist it came from.
#[derive(Serialize, Deserialize, Clone, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct QueueItem {
    pub id: String,
    pub playlist_item_id: String,
}

impl Default for PlayState {
    fn default() -> Self {
        Self { position_ticks: None, can_seek: false, is_paused: false, is_muted: false, volume_level: None, audio_stream_index: None, subtitle_stream_index: None,
            media_source_id: None, play_method: None, repeat_mode: "RepeatNone".to_owned(), playback_order: "Default".to_owned(), live_stream_id: None }
    }
}
