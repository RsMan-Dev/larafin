//! Users with their policy and configuration, devices and access schedules.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Values, col, values};
use laravel::str::Uuid;

use crate::convert::{created, instant, now};
use crate::tables::read;
use laravel::model::create;
use larafin_accounts::{DAYS, hash};
use larafin_db::{AccessSchedule, Device, User, UserConfiguration, UserPolicy};

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct UserRow {
    Id: Uuid,
    Username: String,
    Password: Option<String>,
    LastLoginDate: Option<String>,
    LastActivityDate: Option<String>,
    EnableUserPreferenceAccess: bool,
    InvalidLoginAttemptCount: i64,
    LoginAttemptsBeforeLockout: Option<i64>,
    MaxActiveSessions: i64,
    RemoteClientBitrateLimit: Option<i64>,
    MaxParentalRatingScore: Option<i64>,
    MaxParentalRatingSubScore: Option<i64>,
    SyncPlayAccess: i64,
    AuthenticationProviderId: String,
    PasswordResetProviderId: String,
    AudioLanguagePreference: Option<String>,
    SubtitleLanguagePreference: Option<String>,
    CastReceiverId: Option<String>,
    SubtitleMode: i64,
    PlayDefaultAudioTrack: bool,
    DisplayCollectionsView: bool,
    DisplayMissingEpisodes: bool,
    EnableLocalPassword: bool,
    HidePlayedInLatest: bool,
    RememberAudioSelections: bool,
    RememberSubtitleSelections: bool,
    EnableNextEpisodeAutoPlay: bool,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PreferenceRow {
    UserId: Option<Uuid>,
    Kind: i64,
    Value: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PermissionRow {
    UserId: Option<Uuid>,
    Kind: i64,
    Value: i64,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DeviceRow {
    UserId: Uuid,
    AccessToken: String,
    AppName: String,
    AppVersion: String,
    DeviceName: String,
    DeviceId: String,
    DateCreated: String,
    DateLastActivity: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ScheduleRow {
    Id: i64,
    UserId: Uuid,
    DayOfWeek: i64,
    StartHour: f64,
    EndHour: f64,
}

/// Jellyfin's access schedules by user; 10.11 has the table, older versions may not.
async fn access_schedules() -> laravel::Result<HashMap<Uuid, Vec<AccessSchedule>>> {
    let mut out: HashMap<Uuid, Vec<AccessSchedule>> = HashMap::new();
    let table = db::table("sqlite_master").connection("jellyfin").filter(col("type").eq("table") & col("name").eq("AccessSchedules")).exists().await?;
    if table {
        for s in read::<ScheduleRow>("AccessSchedules").await? {
            let day = DAYS.get(usize::try_from(s.DayOfWeek).unwrap_or(7)).copied().unwrap_or("Everyday");
            out.entry(s.UserId).or_default().push(AccessSchedule { id: s.Id, user_id: s.UserId.hyphenated().to_string(), day_of_week: day.to_owned(), start_hour: s.StartHour, end_hour: s.EndHour });
        }
    }
    Ok(out)
}

/// Users, their devices, and the set of imported user ids.
pub(crate) async fn accounts() -> laravel::Result<(Vec<Values>, Vec<Values>, HashSet<Uuid>)> {
    let perms: HashMap<(Uuid, i64), i64> =
        db::table("Permissions").connection("jellyfin").filter(db::col("UserId").is_not_null()).get::<PermissionRow>().await?.into_iter().filter_map(|p| Some(((p.UserId?, p.Kind), p.Value))).collect();
    let prefs: HashMap<(Uuid, i64), String> =
        db::table("Preferences").connection("jellyfin").filter(db::col("UserId").is_not_null()).get::<PreferenceRow>().await?.into_iter().filter_map(|p| Some(((p.UserId?, p.Kind), p.Value))).collect();
    let users: Vec<UserRow> = read("Users").await?;
    let user_ids: HashSet<Uuid> = users.iter().map(|u| u.Id).collect();
    let mut schedules = access_schedules().await?;
    let now = now();
    let users = users
        .into_iter()
        .map(|u| {
            let flag = |kind| perms.get(&(u.Id, kind)) == Some(&1);
            let policy = policy(&u, |kind, default| perms.get(&(u.Id, kind)).map_or(default, |v| *v == 1), |kind| preference(prefs.get(&(u.Id, kind))), schedules.remove(&u.Id).unwrap_or_default());
            let configuration = configuration(&u, |kind| preference(prefs.get(&(u.Id, kind))));
            values! {
                id: u.Id,
                name: u.Username,
                jellyfin_password: u.Password.clone(),
                password: u.Password.unwrap_or_default(),
                is_admin: flag(0),
                is_disabled: flag(2),
                policy: db::Json(policy),
                configuration: db::Json(configuration),
                last_login_at: u.LastLoginDate.as_deref().and_then(instant),
                last_activity_at: u.LastActivityDate.as_deref().and_then(instant),
                created_at: now,
                updated_at: now,
            }
        })
        .collect();
    let devices = read::<DeviceRow>("Devices")
        .await?
        .into_iter()
        .filter(|d| !d.AccessToken.is_empty() && user_ids.contains(&d.UserId))
        .map(|d| {
            values! {
                user_id: d.UserId,
                access_token: hash(&d.AccessToken),
                device_id: d.DeviceId,
                device_name: d.DeviceName,
                app_name: d.AppName,
                app_version: d.AppVersion,
                last_activity_at: instant(&d.DateLastActivity),
                created_at: created(Some(&d.DateCreated)),
                updated_at: now,
            }
        })
        .collect();
    Ok((users, devices, user_ids))
}

/// Jellyfin's `UserPolicy` of `u`, from its `Permissions` (by `PermissionKind`) and `Preferences` (by `PreferenceKind`) rows.
fn policy(u: &UserRow, flag: impl Fn(i64, bool) -> bool, list: impl Fn(i64) -> Vec<String>, schedules: Vec<AccessSchedule>) -> UserPolicy {
    let d = UserPolicy::default();
    UserPolicy {
        access_schedules: schedules,
        is_administrator: flag(0, false),
        is_hidden: flag(1, d.is_hidden),
        is_disabled: flag(2, false),
        enable_shared_device_control: flag(3, d.enable_shared_device_control),
        enable_remote_access: flag(4, d.enable_remote_access),
        enable_live_tv_management: flag(5, d.enable_live_tv_management),
        enable_live_tv_access: flag(6, d.enable_live_tv_access),
        enable_media_playback: flag(7, d.enable_media_playback),
        enable_audio_playback_transcoding: flag(8, d.enable_audio_playback_transcoding),
        enable_video_playback_transcoding: flag(9, d.enable_video_playback_transcoding),
        enable_content_deletion: flag(10, d.enable_content_deletion),
        enable_content_downloading: flag(11, d.enable_content_downloading),
        enable_sync_transcoding: flag(12, d.enable_sync_transcoding),
        enable_media_conversion: flag(13, d.enable_media_conversion),
        enable_all_devices: flag(14, d.enable_all_devices),
        enable_all_channels: flag(15, d.enable_all_channels),
        enable_all_folders: flag(16, d.enable_all_folders),
        enable_public_sharing: flag(17, d.enable_public_sharing),
        enable_remote_control_of_other_users: flag(18, d.enable_remote_control_of_other_users),
        enable_playback_remuxing: flag(19, d.enable_playback_remuxing),
        force_remote_source_transcoding: flag(20, d.force_remote_source_transcoding),
        enable_collection_management: flag(21, d.enable_collection_management),
        enable_subtitle_management: flag(22, d.enable_subtitle_management),
        enable_lyric_management: flag(23, d.enable_lyric_management),
        blocked_tags: list(0),
        blocked_channels: list(1),
        blocked_media_folders: list(2),
        enabled_devices: list(3),
        enabled_channels: list(4),
        enabled_folders: list(5),
        enable_content_deletion_from_folders: list(6),
        block_unrated_items: list(10),
        allowed_tags: list(12),
        enable_user_preference_access: u.EnableUserPreferenceAccess,
        invalid_login_attempt_count: u.InvalidLoginAttemptCount,
        login_attempts_before_lockout: u.LoginAttemptsBeforeLockout.unwrap_or(-1),
        max_active_sessions: u.MaxActiveSessions,
        remote_client_bitrate_limit: u.RemoteClientBitrateLimit.unwrap_or(0),
        max_parental_rating: u.MaxParentalRatingScore.map(|v| v as i32),
        max_parental_sub_rating: u.MaxParentalRatingSubScore.map(|v| v as i32),
        sync_play_access: ["CreateAndJoinGroups", "JoinGroups", "None"].get(u.SyncPlayAccess as usize).unwrap_or(&"CreateAndJoinGroups").to_string(),
        authentication_provider_id: u.AuthenticationProviderId.clone(),
        password_reset_provider_id: u.PasswordResetProviderId.clone(),
    }
}

/// Jellyfin's `UserConfiguration` of `u`, from its columns and its `Preferences` rows.
fn configuration(u: &UserRow, list: impl Fn(i64) -> Vec<String>) -> UserConfiguration {
    UserConfiguration {
        play_default_audio_track: u.PlayDefaultAudioTrack,
        subtitle_language_preference: u.SubtitleLanguagePreference.clone(),
        display_missing_episodes: u.DisplayMissingEpisodes,
        grouped_folders: list(9),
        subtitle_mode: ["Default", "Always", "OnlyForced", "None", "Smart"].get(u.SubtitleMode as usize).unwrap_or(&"Default").to_string(),
        display_collections_view: u.DisplayCollectionsView,
        enable_local_password: u.EnableLocalPassword,
        ordered_views: list(11),
        latest_items_excludes: list(7),
        my_media_excludes: list(8),
        hide_played_in_latest: u.HidePlayedInLatest,
        remember_audio_selections: u.RememberAudioSelections,
        remember_subtitle_selections: u.RememberSubtitleSelections,
        enable_next_episode_auto_play: u.EnableNextEpisodeAutoPlay,
        audio_language_preference: u.AudioLanguagePreference.clone(),
        // Jellyfin falls back to its first receiver for an unknown id.
        cast_receiver_id: Some(u.CastReceiverId.clone().filter(|c| c == "6F511C87").unwrap_or_else(|| "F007D354".into())),
    }
}

/// A preference value as Jellyfin stores it: comma-separated, ids with dashes; the API sends ids without.
fn preference(value: Option<&String>) -> Vec<String> {
    value.map_or_else(Vec::new, |v| larafin_media_source::csv(v).iter().map(|x| Uuid::parse_str(x).map_or_else(|_| x.to_string(), |id| id.simple().to_string())).collect())
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct KeyRow {
    Name: String,
    AccessToken: String,
    DateLastActivity: String,
    DateCreated: String,
}

/// Jellyfin's API keys, held by the first administrator as `POST /Auth/Keys` does.
pub(crate) async fn api_keys() -> laravel::Result<u64> {
    let Some(owner) = User::first_where(User::is_admin.eq(true)).await? else { return Ok(0) };
    let keys: Vec<KeyRow> = read("ApiKeys").await?;
    for k in &keys {
        let short: String = k.AccessToken.chars().take(8).collect();
        create!(Device { user_id: owner.id, access_token: larafin_accounts::hash(&k.AccessToken), device_id: format!("api-key-{short}"), device_name: &k.Name, app_name: &k.Name, app_version: "", api_key: k.AccessToken.clone(), last_activity_at: instant(&k.DateLastActivity), created_at: created(Some(&k.DateCreated)) }).await?;
    }
    Ok(keys.len() as u64)
}
