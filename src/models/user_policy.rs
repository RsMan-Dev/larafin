//! A user's Jellyfin policy: the `policy` column, the body of `POST /Users/{id}/Policy` and the `Policy` of a user's response.

use laravel::db;
use serde::{Deserialize, Serialize};

/// Jellyfin's `UserPolicy`, defaults included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, laravel::validation::Validate, db::Json, schemars::JsonSchema)]
#[validate(anyone)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserPolicy {
    pub is_administrator: bool,
    pub is_disabled: bool,
    pub is_hidden: bool,
    pub enable_collection_management: bool,
    pub enable_subtitle_management: bool,
    pub enable_lyric_management: bool,
    pub blocked_tags: Vec<String>,
    pub allowed_tags: Vec<String>,
    pub enable_user_preference_access: bool,
    pub access_schedules: Vec<AccessSchedule>,
    pub block_unrated_items: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_parental_rating: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_parental_sub_rating: Option<i32>,
    pub enable_remote_control_of_other_users: bool,
    pub enable_shared_device_control: bool,
    pub enable_remote_access: bool,
    pub enable_live_tv_management: bool,
    pub enable_live_tv_access: bool,
    pub enable_media_playback: bool,
    pub enable_audio_playback_transcoding: bool,
    pub enable_video_playback_transcoding: bool,
    pub enable_playback_remuxing: bool,
    pub force_remote_source_transcoding: bool,
    pub enable_content_deletion: bool,
    pub enable_content_deletion_from_folders: Vec<String>,
    pub enable_content_downloading: bool,
    pub enable_sync_transcoding: bool,
    pub enable_media_conversion: bool,
    pub enabled_devices: Vec<String>,
    pub enable_all_devices: bool,
    pub enabled_channels: Vec<String>,
    pub enable_all_channels: bool,
    pub enabled_folders: Vec<String>,
    pub enable_all_folders: bool,
    pub invalid_login_attempt_count: i64,
    pub login_attempts_before_lockout: i64,
    pub max_active_sessions: i64,
    pub enable_public_sharing: bool,
    pub blocked_media_folders: Vec<String>,
    pub blocked_channels: Vec<String>,
    pub remote_client_bitrate_limit: i64,
    pub authentication_provider_id: String,
    pub password_reset_provider_id: String,
    pub sync_play_access: String,
}

/// One allowed time window of a user; Jellyfin's `AccessSchedule`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct AccessSchedule {
    pub id: i64,
    pub user_id: String,
    pub day_of_week: String,
    pub start_hour: f64,
    pub end_hour: f64,
}

impl Default for UserPolicy {
    fn default() -> Self {
        Self {
            is_administrator: false,
            is_disabled: false,
            is_hidden: true,
            enable_collection_management: false,
            enable_subtitle_management: false,
            enable_lyric_management: false,
            blocked_tags: vec![],
            allowed_tags: vec![],
            enable_user_preference_access: true,
            access_schedules: vec![],
            block_unrated_items: vec![],
            max_parental_rating: None,
            max_parental_sub_rating: None,
            enable_remote_control_of_other_users: false,
            enable_shared_device_control: true,
            enable_remote_access: true,
            enable_live_tv_management: false,
            enable_live_tv_access: true,
            enable_media_playback: true,
            enable_audio_playback_transcoding: true,
            enable_video_playback_transcoding: true,
            enable_playback_remuxing: true,
            force_remote_source_transcoding: false,
            enable_content_deletion: false,
            enable_content_deletion_from_folders: vec![],
            enable_content_downloading: true,
            enable_sync_transcoding: true,
            enable_media_conversion: true,
            enabled_devices: vec![],
            enable_all_devices: true,
            enabled_channels: vec![],
            enable_all_channels: true,
            enabled_folders: vec![],
            enable_all_folders: true,
            invalid_login_attempt_count: 0,
            login_attempts_before_lockout: -1,
            max_active_sessions: 0,
            enable_public_sharing: true,
            blocked_media_folders: vec![],
            blocked_channels: vec![],
            remote_client_bitrate_limit: 0,
            authentication_provider_id: "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider".into(),
            password_reset_provider_id: "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider".into(),
            sync_play_access: "CreateAndJoinGroups".into(),
        }
    }
}

/// The user's policy, with the admin and disabled flags taken from their columns.
pub fn policy(user: &super::User) -> UserPolicy {
    UserPolicy { is_administrator: user.is_admin, is_disabled: user.is_disabled, ..user.policy.as_ref().map(|p| p.value().clone()).unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::UserPolicy;

    #[test]
    fn empty_policy_reads_back_jellyfin_defaults() {
        let policy: UserPolicy = serde_json::from_str("{}").unwrap();
        assert_eq!(policy, UserPolicy::default());
        let json = serde_json::to_value(&policy).unwrap();
        assert_eq!(json["IsHidden"], true);
        assert_eq!(json["LoginAttemptsBeforeLockout"], -1);
    }

    /// The keys of the defaults this type replaces, Jellyfin's names as the response showed them.
    #[test]
    fn keys_match_the_old_defaults() {
        let old: serde_json::Map<String, serde_json::Value> = serde_json::from_str(r#"{"is_hidden": true, "enable_collection_management": false, "enable_subtitle_management": false, "enable_lyric_management": false,
    "blocked_tags": [], "allowed_tags": [], "enable_user_preference_access": true, "access_schedules": [], "block_unrated_items": [],
    "enable_remote_control_of_other_users": false, "enable_shared_device_control": true, "enable_remote_access": true, "enable_live_tv_management": false,
    "enable_live_tv_access": true, "enable_media_playback": true, "enable_audio_playback_transcoding": true, "enable_video_playback_transcoding": true,
    "enable_playback_remuxing": true, "force_remote_source_transcoding": false, "enable_content_deletion": false, "enable_content_deletion_from_folders": [],
    "enable_content_downloading": true, "enable_sync_transcoding": true, "enable_media_conversion": true, "enabled_devices": [], "enable_all_devices": true,
    "enabled_channels": [], "enable_all_channels": false, "enabled_folders": [], "enable_all_folders": true, "invalid_login_attempt_count": 0,
    "login_attempts_before_lockout": -1, "max_active_sessions": 0, "enable_public_sharing": false, "blocked_media_folders": [], "blocked_channels": [],
    "remote_client_bitrate_limit": 0, "authentication_provider_id": "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider",
    "password_reset_provider_id": "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider", "sync_play_access": "CreateAndJoinGroups"}"#).unwrap();
        let mut expected: Vec<String> = old.keys().map(|k| k.split('_').map(|p| p[..1].to_uppercase() + &p[1..]).collect::<String>()).chain(["IsAdministrator".to_owned(), "IsDisabled".to_owned()]).collect();
        let mut keys: Vec<String> = serde_json::to_value(UserPolicy::default()).unwrap().as_object().unwrap().keys().cloned().collect();
        expected.sort();
        keys.sort();
        assert_eq!(keys, expected);
    }
}
