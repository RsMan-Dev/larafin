//! A user's display and playback preferences: the `configuration` column, the body of `POST /Users/Configuration` and a user's response.

use laravel::db;
use serde::{Deserialize, Serialize};

/// Jellyfin's `UserConfiguration`, defaults included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, laravel::validation::Validate, db::Json, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct UserConfiguration {
    pub play_default_audio_track: bool,
    #[serde(serialize_with = "none_as_empty")]
    pub subtitle_language_preference: Option<String>,
    pub display_missing_episodes: bool,
    pub grouped_folders: Vec<String>,
    pub subtitle_mode: String,
    pub display_collections_view: bool,
    pub enable_local_password: bool,
    pub ordered_views: Vec<String>,
    pub latest_items_excludes: Vec<String>,
    pub my_media_excludes: Vec<String>,
    pub hide_played_in_latest: bool,
    pub remember_audio_selections: bool,
    pub remember_subtitle_selections: bool,
    pub enable_next_episode_auto_play: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_language_preference: Option<String>,
    #[serde(serialize_with = "none_as_empty")]
    pub cast_receiver_id: Option<String>,
}

/// Jellyfin's fields are nullable; an empty string sent back arrives as null once empty strings are converted.

/// Clients send `null` for these strings (validation accepts it only on an `Option`); Jellyfin answers `""`.
fn none_as_empty<S: serde::Serializer>(value: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(value.as_deref().unwrap_or_default())
}

impl Default for UserConfiguration {
    fn default() -> Self {
        Self {
            play_default_audio_track: true,
            subtitle_language_preference: None,
            display_missing_episodes: false,
            grouped_folders: vec![],
            subtitle_mode: "Default".into(),
            display_collections_view: false,
            enable_local_password: false,
            ordered_views: vec![],
            latest_items_excludes: vec![],
            my_media_excludes: vec![],
            hide_played_in_latest: true,
            remember_audio_selections: true,
            remember_subtitle_selections: true,
            enable_next_episode_auto_play: true,
            audio_language_preference: None,
            cast_receiver_id: Some("F007D354".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UserConfiguration;

    /// The keys of the defaults this type replaces, Jellyfin's names as the response showed them.
    #[test]
    fn keys_match_the_old_defaults() {
        let old: serde_json::Map<String, serde_json::Value> = serde_json::from_str(r#"{"play_default_audio_track": true, "subtitle_language_preference": "", "display_missing_episodes": false,
    "grouped_folders": [], "subtitle_mode": "Default", "display_collections_view": false, "enable_local_password": false, "ordered_views": [],
    "latest_items_excludes": [], "my_media_excludes": [], "hide_played_in_latest": true, "remember_audio_selections": true,
    "remember_subtitle_selections": true, "enable_next_episode_auto_play": true, "cast_receiver_id": ""}"#).unwrap();
        let mut expected: Vec<String> = old.keys().map(|k| k.split('_').map(|p| p[..1].to_uppercase() + &p[1..]).collect::<String>()).collect();
        let mut keys: Vec<String> = serde_json::to_value(UserConfiguration::default()).unwrap().as_object().unwrap().keys().cloned().collect();
        expected.sort();
        keys.sort();
        assert_eq!(keys, expected);
    }
}
