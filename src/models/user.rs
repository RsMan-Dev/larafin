use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Changes, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::models::{AccountChanging, Image, LazyJson, UserConfiguration, UserPolicy};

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


/// The token cache keeps the user; the guard's own activity stamps leave it alone.
fn cuts_access(column: &str) -> bool {
    !matches!(column, "last_activity_at" | "updated_at")
}

#[larafin_macros::extend_serialize]
#[model(hooks)]
#[derive(Authenticatable)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    #[serde(serialize_with = "crate::models::wire::id")]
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
    #[serde(skip)]
    pub configuration: Option<LazyJson<UserConfiguration>>,
    #[serde(skip)]
    pub image: Option<LazyJson<Image>>,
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

impl Hooks for User {
    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.columns().any(cuts_access) {
            AccountChanging.dispatch().await?;
        }
        Ok(())
    }

    async fn deleting(&self) -> laravel::Result<()> {
        AccountChanging.dispatch().await
    }
}

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.unique().name(),
            password: "password",
        })
    }
}

impl User {
    /// Jellyfin's `GetUserByName`: a name matches whatever its case.
    pub async fn named(name: &str) -> laravel::Result<Option<User>> {
        let name = name.to_lowercase();
        // Every user is read: SQLite folds only ASCII case, and Jellyfin keeps them all in memory too.
        Ok(User::query().get().await?.into_iter().find(|u| u.name.to_lowercase() == name))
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

#[cfg(test)]
mod tests {
    use super::cuts_access;

    #[test]
    fn a_write_of_the_guard_stamps_does_not_cut_access() {
        assert!(!cuts_access("last_activity_at"));
        assert!(!cuts_access("updated_at"));
    }

    #[test]
    fn a_write_of_any_other_column_cuts_access() {
        assert!(cuts_access("is_disabled"));
        assert!(cuts_access("password"));
        assert!(cuts_access("last_login_at"));
    }
}
