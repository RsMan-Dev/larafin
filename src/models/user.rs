use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::models::{Image, UserConfiguration, UserPolicy};

/// The snake_case keys of the policy and configuration documents, and the name each one has now.
const RENAMES: [(&str, &str); 58] = [
    ("is_administrator", "IsAdministrator"), ("is_disabled", "IsDisabled"), ("is_hidden", "IsHidden"), ("enable_collection_management", "EnableCollectionManagement"),
    ("enable_subtitle_management", "EnableSubtitleManagement"), ("enable_lyric_management", "EnableLyricManagement"), ("blocked_tags", "BlockedTags"), ("allowed_tags", "AllowedTags"),
    ("enable_user_preference_access", "EnableUserPreferenceAccess"), ("access_schedules", "AccessSchedules"), ("block_unrated_items", "BlockUnratedItems"), ("max_parental_rating", "MaxParentalRating"),
    ("max_parental_sub_rating", "MaxParentalSubRating"), ("enable_remote_control_of_other_users", "EnableRemoteControlOfOtherUsers"), ("enable_shared_device_control", "EnableSharedDeviceControl"), ("enable_remote_access", "EnableRemoteAccess"),
    ("enable_live_tv_management", "EnableLiveTvManagement"), ("enable_live_tv_access", "EnableLiveTvAccess"), ("enable_media_playback", "EnableMediaPlayback"), ("enable_audio_playback_transcoding", "EnableAudioPlaybackTranscoding"),
    ("enable_video_playback_transcoding", "EnableVideoPlaybackTranscoding"), ("enable_playback_remuxing", "EnablePlaybackRemuxing"), ("force_remote_source_transcoding", "ForceRemoteSourceTranscoding"), ("enable_content_deletion", "EnableContentDeletion"),
    ("enable_content_deletion_from_folders", "EnableContentDeletionFromFolders"), ("enable_content_downloading", "EnableContentDownloading"), ("enable_sync_transcoding", "EnableSyncTranscoding"), ("enable_media_conversion", "EnableMediaConversion"),
    ("enabled_devices", "EnabledDevices"), ("enable_all_devices", "EnableAllDevices"), ("enabled_channels", "EnabledChannels"), ("enable_all_channels", "EnableAllChannels"),
    ("enabled_folders", "EnabledFolders"), ("enable_all_folders", "EnableAllFolders"), ("invalid_login_attempt_count", "InvalidLoginAttemptCount"), ("login_attempts_before_lockout", "LoginAttemptsBeforeLockout"),
    ("max_active_sessions", "MaxActiveSessions"), ("enable_public_sharing", "EnablePublicSharing"), ("blocked_media_folders", "BlockedMediaFolders"), ("blocked_channels", "BlockedChannels"),
    ("remote_client_bitrate_limit", "RemoteClientBitrateLimit"), ("authentication_provider_id", "AuthenticationProviderId"), ("password_reset_provider_id", "PasswordResetProviderId"), ("sync_play_access", "SyncPlayAccess"),
    ("play_default_audio_track", "PlayDefaultAudioTrack"), ("subtitle_language_preference", "SubtitleLanguagePreference"), ("display_missing_episodes", "DisplayMissingEpisodes"), ("grouped_folders", "GroupedFolders"),
    ("subtitle_mode", "SubtitleMode"), ("display_collections_view", "DisplayCollectionsView"), ("enable_local_password", "EnableLocalPassword"), ("ordered_views", "OrderedViews"),
    ("latest_items_excludes", "LatestItemsExcludes"), ("my_media_excludes", "MyMediaExcludes"), ("hide_played_in_latest", "HidePlayedInLatest"), ("remember_audio_selections", "RememberAudioSelections"),
    ("remember_subtitle_selections", "RememberSubtitleSelections"), ("enable_next_episode_auto_play", "EnableNextEpisodeAutoPlay")
];


#[larafin_macros::extend_serialize]
#[model]
#[derive(Authenticatable)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    #[serde(skip_serializing)]
    pub is_admin: bool,
    #[default]
    #[serde(skip_serializing)]
    pub is_disabled: bool,
    #[serde(skip_serializing)]
    pub policy: Option<UserPolicy>,
    #[serde(skip_serializing)]
    pub configuration: Option<UserConfiguration>,
    #[serde(skip_serializing)]
    pub image: Option<Image>,
    #[serde(skip_serializing)]
    pub last_login_at: Option<Timestamp>,
    #[serde(skip_serializing)]
    pub last_activity_at: Option<Timestamp>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// The password hashed as Jellyfin does, kept for a move back to Jellyfin.
    #[serde(skip)]
    pub jellyfin_password: Option<String>,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.unique().name(),
            password: "password",
        })
    }
}

impl User {
    /// Hashes imported from Jellyfin are checked once, then replaced by a Laravel hash.
    pub async fn upgrade_imported_password(&mut self, password: &str) -> laravel::Result<bool> {
        if !self.password.as_str().starts_with("$PBKDF2") || !crate::jellyfin::password::verify(self.password.as_str(), password) {
            return Ok(false);
        }
        update!(self { password: password }).await?;
        Ok(true)
    }

    /// Keeps a Jellyfin hash of a password just set or checked, so the account can go back to Jellyfin.
    pub async fn keep_jellyfin_password(&mut self, password: &str) -> laravel::Result<()> {
        update!(self { jellyfin_password: Some(crate::jellyfin::password::hash(password)) }).await?;
        Ok(())
    }

    /// Renames the keys of one stored document; when the new name is already there, it wins and the old key goes.
    pub fn rename_keys(document: &mut Map<String, Value>) {
        for (old, new) in RENAMES {
            if let Some(value) = document.remove(old) {
                document.entry(new).or_insert(value);
            }
        }
    }
}
