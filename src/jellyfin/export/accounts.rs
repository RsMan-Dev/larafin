//! Our users, their policy and configuration, and their API keys, written into Jellyfin's `Users`, `Permissions`,
//! `Preferences`, `AccessSchedules` and `ApiKeys`. Jellyfin's accounts we do not have are removed with their rows.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Values, col, values};
use laravel::str::Uuid;

use super::date;
use crate::jellyfin::import::DAYS;
use crate::models::{Device, User, UserPolicy};

const SYNC_PLAY: [&str; 3] = ["CreateAndJoinGroups", "JoinGroups", "None"];
const SUBTITLE_MODES: [&str; 5] = ["Default", "Always", "OnlyForced", "None", "Smart"];

/// The columns of `table` in the Jellyfin database; Jellyfin's versions do not have the same ones.
async fn columns(table: &str) -> laravel::Result<HashSet<String>> {
    let jellyfin = db::connection("jellyfin")?;
    Ok(jellyfin.schema().columns(table).await?.into_iter().map(|c| c.name).collect())
}

/// The values of `pairs` that `cols` has, as one row.
fn present(cols: &HashSet<String>, pairs: Vec<(&str, db::Value<'static>)>) -> Values {
    pairs.into_iter().filter(|(c, _)| cols.contains(*c)).fold(Values::new(), |v, (c, x)| v.set(c, x))
}

/// Jellyfin's `PermissionKind` 0..23 as flags: the user's admin and disabled flags, then its policy's.
fn flags(user: &User, p: &UserPolicy) -> [bool; 24] {
    [
        user.is_admin, p.is_hidden, user.is_disabled, p.enable_shared_device_control, p.enable_remote_access, p.enable_live_tv_management,
        p.enable_live_tv_access, p.enable_media_playback, p.enable_audio_playback_transcoding, p.enable_video_playback_transcoding,
        p.enable_content_deletion, p.enable_content_downloading, p.enable_sync_transcoding, p.enable_media_conversion, p.enable_all_devices,
        p.enable_all_channels, p.enable_all_folders, p.enable_public_sharing, p.enable_remote_control_of_other_users, p.enable_playback_remuxing,
        p.force_remote_source_transcoding, p.enable_collection_management, p.enable_subtitle_management, p.enable_lyric_management,
    ]
}

/// A list as Jellyfin stores a preference: comma-separated, ids with dashes.
fn preference(list: &[String]) -> String {
    list.iter().map(|x| Uuid::parse_str(x).map_or_else(|_| x.clone(), |id| id.hyphenated().to_string())).collect::<Vec<_>>().join(",")
}

/// Removes the account `id` from every Jellyfin table that holds one of its rows.
async fn purge(id: &str) -> laravel::Result<()> {
    let jellyfin = db::connection("jellyfin")?;
    let by_user = |table: &'static str| db::table(table).connection("jellyfin").filter(col("UserId").eq(id));
    for table in ["Permissions", "Preferences", "AccessSchedules", "ItemDisplayPreferences", "CustomItemDisplayPreferences", "UserData"] {
        if jellyfin.schema().has_table(table).await? {
            by_user(table).delete().await?;
        }
    }
    if jellyfin.schema().has_table("DisplayPreferences").await? {
        let homes: Vec<i64> = by_user("DisplayPreferences").pluck("Id").await?;
        for home in homes {
            db::table("HomeSection").connection("jellyfin").filter(col("DisplayPreferencesId").eq(home)).delete().await?;
        }
        by_user("DisplayPreferences").delete().await?;
    }
    db::table("Users").connection("jellyfin").filter(col("Id").eq(id)).delete().await?;
    Ok(())
}

/// Writes our users into `Users` with their rows, and removes the Jellyfin accounts we do not have.
pub(super) async fn users() -> laravel::Result<u64> {
    let jellyfin = |table: &str| db::table(table).connection("jellyfin");
    let users = User::query().get().await?;
    let ours: HashSet<Uuid> = users.iter().map(|u| u.id).collect();
    let theirs: Vec<String> = jellyfin("Users").pluck("Id").await?;
    for id in theirs.iter().filter(|id| Uuid::parse_str(id).is_ok_and(|id| !ours.contains(&id))) {
        purge(id).await?;
    }
    let (user_cols, perm_cols, pref_cols) = (columns("Users").await?, columns("Permissions").await?, columns("Preferences").await?);
    #[allow(non_snake_case)]
    #[derive(db::FromRow)]
    struct Internal {
        Id: String,
        InternalId: i64,
    }
    // A user already in Jellyfin keeps its InternalId, so a second export changes nothing.
    let internal: HashMap<String, i64> = if user_cols.contains("InternalId") {
        jellyfin("Users").select(["Id", "InternalId"]).get::<Internal>().await?.into_iter().map(|r| (r.Id.to_uppercase(), r.InternalId)).collect()
    } else {
        HashMap::new()
    };
    let mut next = internal.values().copied().max().unwrap_or(0);
    for user in &users {
        // Jellyfin keeps its Guid columns as upper-case text and looks them up the same way.
        let id = user.id.hyphenated().to_string().to_uppercase();
        let policy = user.policy.as_ref().map(|p| p.value().clone()).unwrap_or_default();
        let configuration = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
        for table in ["Permissions", "Preferences", "AccessSchedules"] {
            jellyfin(table).filter(col("UserId").eq(id.as_str())).delete().await?;
        }
        jellyfin("Users").filter(col("Id").eq(id.as_str())).delete().await?;
        let internal_id = internal.get(&id).copied().unwrap_or_else(|| {
            next += 1;
            next
        });
        let password = user.jellyfin_password.clone().or_else(|| Some(user.password.as_str().to_owned()).filter(|p| p.starts_with("$PBKDF2")));
        let (sync_play, subtitle_mode) = (SYNC_PLAY.iter().position(|s| *s == policy.sync_play_access).unwrap_or(0), SUBTITLE_MODES.iter().position(|s| *s == configuration.subtitle_mode).unwrap_or(0));
        let row = present(&user_cols, vec![
            ("Id", id.clone().into()),
            ("Username", user.name.clone().into()),
            ("NormalizedUsername", user.name.to_uppercase().into()),
            ("Password", password.into()),
            ("InternalId", internal_id.into()),
            ("RowVersion", 0i64.into()),
            ("MustUpdatePassword", false.into()),
            // larafin shows every user without auto-login (api/users.rs), so that is what goes back.
            ("EnableAutoLogin", false.into()),
            ("LastLoginDate", user.last_login_at.map(date).into()),
            ("LastActivityDate", user.last_activity_at.map(date).into()),
            ("EnableUserPreferenceAccess", policy.enable_user_preference_access.into()),
            ("InvalidLoginAttemptCount", policy.invalid_login_attempt_count.into()),
            // NULL is Jellyfin's "no limit": the import reads it as -1 or 0, so those go back to NULL.
            ("LoginAttemptsBeforeLockout", Some(policy.login_attempts_before_lockout).filter(|v| *v != -1).into()),
            ("MaxActiveSessions", policy.max_active_sessions.into()),
            ("RemoteClientBitrateLimit", Some(policy.remote_client_bitrate_limit).filter(|v| *v != 0).into()),
            ("MaxParentalRatingScore", policy.max_parental_rating.map(i64::from).into()),
            ("MaxParentalRatingSubScore", policy.max_parental_sub_rating.map(i64::from).into()),
            ("SyncPlayAccess", (sync_play as i64).into()),
            ("AudioLanguagePreference", configuration.audio_language_preference.clone().into()),
            ("SubtitleLanguagePreference", configuration.subtitle_language_preference.clone().filter(|s| !s.is_empty()).into()),
            // Jellyfin shows a NULL receiver as its first one, which the import stores in full: that one goes back as NULL.
            ("CastReceiverId", configuration.cast_receiver_id.clone().filter(|c| c != "F007D354").into()),
            ("SubtitleMode", (subtitle_mode as i64).into()),
            ("PlayDefaultAudioTrack", configuration.play_default_audio_track.into()),
            ("DisplayCollectionsView", configuration.display_collections_view.into()),
            ("DisplayMissingEpisodes", configuration.display_missing_episodes.into()),
            ("EnableLocalPassword", configuration.enable_local_password.into()),
            ("HidePlayedInLatest", configuration.hide_played_in_latest.into()),
            ("RememberAudioSelections", configuration.remember_audio_selections.into()),
            ("RememberSubtitleSelections", configuration.remember_subtitle_selections.into()),
            ("EnableNextEpisodeAutoPlay", configuration.enable_next_episode_auto_play.into()),
            ("AuthenticationProviderId", policy.authentication_provider_id.clone().into()),
            ("PasswordResetProviderId", policy.password_reset_provider_id.clone().into()),
        ]);
        jellyfin("Users").insert(row).await?;
        for (kind, on) in flags(user, &policy).into_iter().enumerate() {
            let row = present(&perm_cols, vec![("UserId", id.clone().into()), ("Kind", (kind as i64).into()), ("Value", i64::from(on).into()), ("RowVersion", 0i64.into())]);
            jellyfin("Permissions").insert(row).await?;
        }
        let lists: [(i64, &Vec<String>); 13] = [
            (0, &policy.blocked_tags), (1, &policy.blocked_channels), (2, &policy.blocked_media_folders), (3, &policy.enabled_devices),
            (4, &policy.enabled_channels), (5, &policy.enabled_folders), (6, &policy.enable_content_deletion_from_folders),
            (7, &configuration.latest_items_excludes), (8, &configuration.my_media_excludes), (9, &configuration.grouped_folders),
            (10, &policy.block_unrated_items), (11, &configuration.ordered_views), (12, &policy.allowed_tags),
        ];
        for (kind, list) in lists {
            let row = present(&pref_cols, vec![("UserId", id.clone().into()), ("Kind", kind.into()), ("Value", preference(list).into()), ("RowVersion", 0i64.into())]);
            jellyfin("Preferences").insert(row).await?;
        }
        for schedule in &policy.access_schedules {
            let Some(day) = DAYS.iter().position(|d| *d == schedule.day_of_week) else { continue };
            let day = day as i64;
            jellyfin("AccessSchedules").insert(values! { UserId: id.as_str(), DayOfWeek: day, StartHour: schedule.start_hour, EndHour: schedule.end_hour }).await?;
        }
    }
    Ok(users.len() as u64)
}

/// Our API keys (devices with a key) into `ApiKeys`, each replacing the row of its token.
pub(super) async fn api_keys() -> laravel::Result<u64> {
    let jellyfin = |table: &str| db::table(table).connection("jellyfin");
    let mut count = 0;
    for device in Device::query().filter(Device::api_key.is_not_null()).get().await? {
        let Some(token) = device.api_key.as_deref().map(|k| k.to_string()).filter(|k| !k.is_empty()) else { continue };
        jellyfin("ApiKeys").filter(col("AccessToken").eq(token.as_str())).delete().await?;
        let last = device.last_activity_at.unwrap_or(device.created_at);
        jellyfin("ApiKeys").insert(values! { Name: device.device_name.as_str(), AccessToken: token.as_str(), DateCreated: date(device.created_at), DateLastActivity: date(last) }).await?;
        count += 1;
    }
    Ok(count)
}
