//! The server side of jellyfin-web's dashboard: settings, sessions, devices, tasks, storage.
//! Settings we do not act on are stored on the local disk as sent and read back.

use std::collections::HashMap;
use std::sync::LazyLock;

use laravel::cache;
use laravel::db::col;
use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use laravel::str::Uuid;
use larafin_macros::serialize_extension;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::server::Server;
use crate::jellyfin::{auth, resources};
use crate::jellyfin::item_attributes::ItemView;
use crate::jellyfin::socket;
use crate::jellyfin::api::remote::SessionUser;
use crate::models::{Activity, Device, Item, Library, User};
use crate::policies::AdminPolicy;

/// The `system` keys the server fills in: its name and cache size by default, the port flag after the stored values.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SystemDefaults {
    server_name: String,
    cache_size: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct PortAuthorized {
    is_port_authorized: bool,
}

/// Adds typed keys over a section, as Jellyfin's object properties would be written.
fn overlay(out: &mut Value, fields: impl Serialize) {
    if let (Value::Object(map), Value::Object(fields)) = (out, serde_json::to_value(fields).expect("plain fields serialize")) {
        map.extend(fields);
    }
}

/// Jellyfin 10.11's defaults for the fields the dashboard pages read; keys as Jellyfin writes them.
// Value: dashboard sections are free-form configuration, stored and sent with Jellyfin's keys.
fn defaults(key: &str, server: &Server) -> Value {
    static ALL: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../../resources/jellyfin/configuration.json")).expect("valid defaults"));
    let mut out = ALL.get(key).cloned().unwrap_or_else(|| Value::Object(Default::default()));
    if key == "system" {
        overlay(&mut out, SystemDefaults { server_name: server.name.clone(), cache_size: std::thread::available_parallelism().map_or(1, |n| n.get()) * 100 });
    }
    out
}

fn file(key: &str) -> laravel::Result<String> {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(laravel::abort(404));
    }
    Ok(format!("jellyfin/configuration/{}.json", key.to_ascii_lowercase()))
}

/// A section as stored, over its defaults.
// Value: the section is configuration JSON whose keys the dashboard chooses, not a fixed struct.
pub async fn section(key: &str, server: &Server) -> laravel::Result<Value> {
    let mut out = defaults(&key.to_ascii_lowercase(), server);
    let disk = storage::disk("local")?;
    let file = file(key)?;
    if disk.exists(&file).await? {
        let stored: Value = disk.json(&file).await?;
        for (k, v) in stored.as_object().into_iter().flatten() {
            // Jellyfin's XML store drops a null, so a ServerConfiguration property reads back as its initializer.
            if v.is_null() && !out[k].is_null() && key.eq_ignore_ascii_case("system") { continue; }
            out[k] = v.clone();
        }
    }
    if key.eq_ignore_ascii_case("system") {
        // Jellyfin sets it at every start (ApplicationHost.FindParts); we never move ports while running.
        overlay(&mut out, PortAuthorized { is_port_authorized: true });
    }
    Ok(out)
}

const LEGACY_KEY: &str = "jellyfin.legacy_authorization";

/// `EnableLegacyAuthorization` as stored; false unless the operator turned it on (Jellyfin 12 default).
pub async fn legacy_authorization() -> laravel::Result<bool> {
    laravel::cache::store("memory")?
        .remember(LEGACY_KEY, 1.days(), || async {
            let disk = storage::disk("local")?;
            let file = file("system")?;
            if !disk.exists(&file).await? {
                return Ok(false);
            }
            let stored: Value = disk.json(&file).await?;
            Ok(stored["EnableLegacyAuthorization"].as_bool().unwrap_or(false))
        })
        .await
}

const THEME_KEY: &str = "larafin.web_theme";

/// The web UI's theme chosen in the general settings (`webtheme` section): `jellyfin` unless set to `elegantfin`.
pub async fn web_theme() -> laravel::Result<String> {
    laravel::cache::store("memory")?
        .remember(THEME_KEY, 1.days(), || async {
            let stored = section("webtheme", &laravel::config().section::<Server>()).await?;
            Ok(if stored["Theme"] == "elegantfin" { "elegantfin" } else { "jellyfin" }.to_owned())
        })
        .await
}

/// `GET /System/Configuration`: keys are Jellyfin's, sent as stored.
// Value: a dashboard section, sent as stored (see `section`).
pub async fn show(Authenticated(_): Authenticated<User>, server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(section("system", &server).await?))
}

/// `GET /System/Configuration/{key}`
// Value: a dashboard section, sent as stored (see `section`).
pub async fn show_named(Authenticated(_): Authenticated<User>, Params(key): Params<String>, server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(section(&key, &server).await?))
}

async fn store(me: &User, key: &str, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // Value: a dashboard section is stored with whatever keys the client sends.
    let body: Value = request.parse()?;
    if !body.is_object() {
        return Err(laravel::abort(400));
    }
    if key.eq_ignore_ascii_case("branding") {
        // Jellyfin's UpdateBrandingConfiguration takes only these three and keeps the rest, the splash screen file.
        let mut stored = section("branding", &laravel::config().section::<Server>()).await?;
        for name in ["LoginDisclaimer", "CustomCss", "SplashscreenEnabled"] {
            stored[name] = body.get(name).cloned().unwrap_or(if name == "SplashscreenEnabled" { Value::Bool(false) } else { Value::Null });
        }
        save(key, &stored).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    save(key, &body).await?;
    if key.eq_ignore_ascii_case("livetv") {
        crate::jellyfin::live_tv::options::Options::load().await?.ensure_libraries().await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

// Value: a dashboard section, written as sent.
pub async fn save(key: &str, body: &Value) -> laravel::Result<()> {
    storage::disk("local")?.put(&file(key)?, serde_json::to_vec(body)?).await?;
    if key.eq_ignore_ascii_case("system") {
        cache::store("memory")?.forget(resources::CULTURE_KEY).await?;
        cache::store("memory")?.forget(super::localization::COUNTRY_KEY).await?;
        cache::store("memory")?.forget(LEGACY_KEY).await?;
    }
    if key.eq_ignore_ascii_case("webtheme") {
        cache::store("memory")?.forget(THEME_KEY).await?;
    }
    Ok(())
}

/// `POST /System/Configuration`
pub async fn update(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    store(&me, "system", request).await
}

/// `POST /System/Configuration/{key}`
pub async fn update_named(Authenticated(me): Authenticated<User>, Params(key): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    store(&me, &key, request).await
}

fn date(t: Option<laravel::time::Timestamp>) -> Option<String> {
    t.map(|t| t.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Paged<T> {
    items: Vec<T>,
    total_record_count: u64,
    start_index: u64,
}

/// What a client reported it can do (`POST /Sessions/Capabilities`), kept per session.
#[laravel::input]
#[derive(Serialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Capabilities {
    pub playable_media_types: Vec<String>,
    pub supported_commands: Vec<String>,
    pub supports_media_control: bool,
    pub supports_persistent_identifier: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self { playable_media_types: Vec::new(), supported_commands: Vec::new(), supports_media_control: false, supports_persistent_identifier: true }
    }
}

#[laravel::query]
pub struct Recent {
    active_within_seconds: Option<i64>,
    id: Option<String>,
    device_id: Option<String>,
    controllable_by_user_id: Option<String>,
}

/// Devices, most recent first.
async fn devices() -> laravel::Result<Vec<Device>> {
    let mut devices = Device::query().filter(Device::api_key.is_null()).get().await?;
    devices.sort_by_key(|d| std::cmp::Reverse(d.last_activity_at.unwrap_or(d.created_at)));
    Ok(devices)
}

async fn user_names() -> laravel::Result<HashMap<Uuid, String>> {
    Ok(User::query().get().await?.into_iter().map(|u| (u.id, u.name)).collect())
}

/// Jellyfin's `PlayerStateInfo`: what a playback report says, and what `/Sessions` shows of it.
#[derive(Serialize, Deserialize, Clone)]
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
#[derive(Serialize, Deserialize, Clone, laravel::validation::Validate)]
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

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Session {
    id: String,
    user_id: String,
    user_name: String,
    client: String,
    device_name: String,
    device_id: String,
    application_version: String,
    last_activity_date: Option<String>,
    last_playback_check_in: String,
    server_id: String,
    is_active: bool,
    supports_media_control: bool,
    supports_remote_control: bool,
    has_custom_device_name: bool,
    play_state: PlayState,
    capabilities: Capabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    now_playing_item: Option<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    now_viewing_item: Option<Item>,
    additional_users: Vec<SessionUser>,
    now_playing_queue: Vec<QueueItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playlist_item_id: Option<String>,
    playable_media_types: Vec<String>,
    supported_commands: Vec<String>,
}

/// `GET /Sessions?deviceId=`: one session per signed-in device; we keep no playback state for remote control.
pub async fn sessions(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, server: Section<Server>) -> laravel::Result<Response> {
    let (view, mut list) = session_list(&me, q.active_within_seconds, &server).await?;
    if let Some(device) = q.device_id {
        list.retain(|s| s.device_id.eq_ignore_ascii_case(&device));
    }
    if let Some(controlled) = q.controllable_by_user_id.filter(|id| !id.is_empty()) {
        // SessionManager.GetSessions: only sessions the client can drive, and the caller's own unless it may control others.
        if User::find(resources::parse_id(&controlled).or_abort(404)?).await?.is_none() {
            return Ok(Json(Vec::<Session>::new()).into_response());
        }
        let (others, mine) = (resources::policy(&me).enable_remote_control_of_other_users, me.id.simple().to_string());
        list.retain(|s| s.supports_remote_control && (others || s.user_id == mine || s.additional_users.iter().any(|u| u.user_id == mine)));
    }
    Ok(view.scope(|| Json(list).into_response()))
}

/// When this process started serving; forced by the first server tick.
pub static BOOTED: std::sync::LazyLock<i64> = std::sync::LazyLock::new(|| laravel::now().timestamp().as_second());

/// The sessions `me` may see, as Jellyfin's in-memory list: devices active since the server started.
pub async fn session_list(me: &User, active_within_seconds: Option<i64>, server: &Server) -> laravel::Result<(ItemView, Vec<Session>)> {
    let now = laravel::now().timestamp().as_second();
    let admin = AdminPolicy::manage(me);
    let users = user_names().await?;
    let visible: Vec<(Device, String)> = devices().await?.into_iter()
        .map(|d| { let name = users.get(&d.user_id).cloned().unwrap_or_default(); (d, name) })
        .filter(|(d, _)| (admin || d.user_id == me.id) && d.last_activity_at.is_some_and(|t| t.as_second() >= *BOOTED) && active_within_seconds.is_none_or(|s| d.last_activity_at.is_some_and(|t| now - t.as_second() <= s)))
        .collect();
    let ids: Vec<i64> = visible.iter().map(|(d, _)| d.id).collect();
    let (mut shown_ids, added, reported, mut playing) = super::remote::session_state(&ids).await?;
    shown_ids.extend(playing.iter().map(|p| p.as_ref().map(|p| p.item)));
    // One query renders both the viewed and the played items.
    let (view, mut viewing) = super::remote::now_viewing_of(&shown_ids, me, server).await?;
    let now_playing = viewing.split_off(ids.len());
    let states = playing.iter_mut().map(|p| p.take().map(|p| (p.state, p.checked_in, p.queue, p.playlist_item_id)).unwrap_or_else(|| (PlayState::default(), resources::NEVER.to_owned(), Vec::new(), None)));
    let list = visible.into_iter().zip(viewing).zip(added).zip(reported).zip(now_playing.into_iter().zip(states)).map(|(((((d, user), now_viewing_item), additional_users), capabilities), (now_playing_item, (play_state, last_playback_check_in, now_playing_queue, playlist_item_id)))| Session {
        id: d.id.to_string(), user_id: d.user_id.simple().to_string(), user_name: user, client: d.app_name, device_name: d.device_name,
        device_id: d.device_id, application_version: d.app_version, last_activity_date: date(d.last_activity_at), last_playback_check_in, server_id: server.id.clone(),
        // As Jellyfin: controllable when the client says so and its socket can carry the commands.
        is_active: true, supports_media_control: capabilities.supports_media_control && socket::connected(d.id),
        supports_remote_control: capabilities.supports_media_control && socket::connected(d.id), has_custom_device_name: false,
        play_state, now_playing_item,
        playable_media_types: capabilities.playable_media_types.clone(), supported_commands: capabilities.supported_commands.clone(),
        capabilities, now_viewing_item, additional_users, now_playing_queue, playlist_item_id,
    }).collect();
    Ok((view, list))
}

/// What a device response knows beyond the device: its user's name, and the custom names `/Devices/Options` set.
#[derive(Default)]
pub struct DeviceView {
    users: HashMap<Uuid, String>,
    custom_names: HashMap<String, String>,
}

impl DeviceView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = DeviceView, rename_all = "PascalCase")]
impl Device {
    #[append]
    fn last_user_name(&self, view: &DeviceView) -> String {
        view.users.get(&self.user_id).cloned().unwrap_or_default()
    }

    #[append]
    fn last_user_id(&self) -> String {
        self.user_id.simple().to_string()
    }

    #[append(null)]
    fn date_last_activity(&self) -> Option<String> {
        date(self.last_activity_at.or(Some(self.created_at)))
    }

    #[append]
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    /// Only `GET /Devices` fills the custom names; `/Devices/Info` leaves the key out.
    #[append]
    fn custom_name(&self, view: &DeviceView) -> Option<String> {
        view.custom_names.get(&self.device_id).cloned()
    }
}

/// `GET /Devices`: one entry per device id, its latest sign-in.
pub async fn device_index(Authenticated(me): Authenticated<User>, server: Section<Server>) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let names = section("devices", &server).await?;
    let view = DeviceView {
        users: user_names().await?,
        custom_names: names.as_object().into_iter().flatten().filter_map(|(id, name)| Some((id.clone(), name.as_str()?.to_owned()))).collect(),
    };
    let mut seen = std::collections::HashSet::new();
    let items: Vec<Device> = devices().await?.into_iter().filter(|d| seen.insert(d.device_id.clone())).collect();
    Ok(view.scope(|| Json(Paged { total_record_count: items.len() as u64, start_index: 0, items }).into_response()))
}

/// `GET /Devices/Info?id=`
pub async fn device_info(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let view = DeviceView { users: user_names().await?, ..Default::default() };
    let device = devices().await?.into_iter().find(|d| d.device_id == id).or_abort(404)?;
    Ok(view.scope(|| Json(device).into_response()))
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DeviceOptions {
    device_id: String,
    custom_name: Option<String>,
}

/// `GET /Devices/Options?id=`
pub async fn device_options(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, server: Section<Server>) -> laravel::Result<Json<DeviceOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let custom_name = section("devices", &server).await?[&id].as_str().map(str::to_owned);
    Ok(Json(DeviceOptions { device_id: id, custom_name }))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct DeviceOptionsUpdate {
    custom_name: Option<String>,
}

/// `POST /Devices/Options?id=` with `{CustomName}`.
pub async fn device_options_update(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let body: DeviceOptionsUpdate = request.parse()?;
    let mut names = section("devices", &server).await?;
    names[&id] = body.custom_name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).into();
    save("devices", &names).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /Devices?id=`: signs the device out.
pub async fn device_destroy(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    for device in Device::query().filter(Device::device_id.eq(id.clone())).get().await? {
        Device::query().filter(Device::id.eq(device.id)).delete().await?;
        super::users::session_ended(&device, None).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Folder {
    path: String,
    free_space: i64,
    used_space: i64,
    storage_type: Option<String>,
    device_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LibraryStorage {
    id: String,
    name: String,
    folders: Vec<Folder>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Storage {
    program_data_folder: Folder,
    web_folder: Folder,
    image_cache_folder: Folder,
    cache_folder: Folder,
    log_folder: Folder,
    internal_metadata_folder: Folder,
    transcoding_temp_folder: Folder,
    libraries: Vec<LibraryStorage>,
}

/// Free and used bytes of the filesystem holding `path`, by `df`.
async fn space(path: &str) -> (i64, i64) {
    let out = Process::new(["df", "-B1", "--output=avail,used", path]).timeout(10.seconds()).run().await.ok().filter(|r| r.successful());
    let numbers: Vec<i64> = out.map(|r| r.output().split_whitespace().filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    (numbers.first().copied().unwrap_or(-1), numbers.get(1).copied().unwrap_or(-1))
}

/// `GET /System/Info/Storage`
pub async fn storage_info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Storage>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let folder = |path: String, (free, used): (i64, i64)| Folder { path, free_space: free, used_space: used, storage_type: None, device_id: None };
    let local = laravel::config().section::<laravel::config::app::App>().base_path.join("storage").to_string_lossy().into_owned();
    let program = folder(local.clone(), space(&local).await);
    let mut libraries = Vec::new();
    for library in Library::query().order_by(Library::name).get().await? {
        let mut folders = Vec::new();
        for p in library.paths.iter() {
            folders.push(folder(format!("/media/{}", p.trim_matches('/')), space(&crate::models::media_file(p)?.to_string_lossy()).await));
        }
        libraries.push(LibraryStorage { id: library.id.simple().to_string(), name: library.name, folders });
    }
    Ok(Json(Storage { program_data_folder: program.clone(), web_folder: program.clone(), image_cache_folder: program.clone(), cache_folder: program.clone(),
        log_folder: program.clone(), internal_metadata_folder: program.clone(), transcoding_temp_folder: program, libraries }))
}

/// The kinds Jellyfin logs above information.
const ALERTS: [&str; 3] = ["AuthenticationFailed", "UserLockedOut", "ScheduledTaskFailed"];

/// Jellyfin logs its alerts as errors, the rest as information.
fn severity(kind: &str) -> &'static str {
    if ALERTS.contains(&kind) { "Error" } else { "Information" }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ActivityEntry {
    id: i64,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    short_overview: Option<String>,
    #[serde(rename = "Type")]
    kind: String,
    date: String,
    severity: &'static str,
    user_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_id: Option<String>,
}

/// `GET /System/ActivityLog/Entries`: Jellyfin's filters; text ones match as `%x%`; no overview is stored, so that filter finds none.
pub async fn activity(Authenticated(me): Authenticated<User>, Query(q): Query<ActivityQuery>) -> laravel::Result<Json<Paged<ActivityEntry>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut query = Activity::query();
    if let Some(has) = q.has_user_id {
        query = query.filter(if has { Activity::user_id.is_not_null() } else { Activity::user_id.is_null() });
    }
    if let Some(date) = q.max_date.as_deref().map(|t| t.parse::<laravel::time::Timestamp>().map_err(|_| laravel::abort(400))).transpose()? {
        query = query.filter(Activity::created_at.le(date));
    }
    if let Some(name) = q.name.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::name.contains(name));
    }
    if let Some(text) = q.short_overview.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::short_overview.contains(text));
    }
    if q.overview.as_deref().is_some_and(|s| !s.is_empty()) {
        query = query.filter(Activity::id.is_in(Vec::<i64>::new()));
    }
    if let Some(kind) = q.r#type.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::kind.contains(kind));
    }
    if let Some(item) = q.item_id.as_deref().and_then(resources::parse_id) {
        query = query.filter(Activity::item_id.eq(item));
    }
    if let Some(name) = q.username.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::user_id.is_in(User::query().filter(User::name.contains(name)).select_column(User::id)));
    }
    if let Some(level) = q.severity.as_deref().filter(|s| !s.is_empty()) {
        let kinds: Vec<String> = ALERTS.iter().filter(|k| severity(k) == level).map(|k| k.to_string()).collect();
        query = query.filter(if level == "Information" { Activity::kind.is_not_in(ALERTS.map(String::from).to_vec()) } else { Activity::kind.is_in(kinds) });
    }
    let total = query.clone().count().await?;
    let mut ordered = query;
    // Each field takes its order from sortOrder at its position, or the first one.
    let orders: Vec<&str> = q.sort_order.as_deref().unwrap_or_default().split(',').collect();
    for (i, field) in q.sort_by.as_deref().unwrap_or_default().split(',').enumerate() {
        let column = match field {
            "Name" => "name",
            "ShortOverview" => "short_overview",
            "Type" => "kind",
            "DateCreated" => "created_at",
            _ => continue,
        };
        let descending = orders.get(i).or(orders.first()).is_some_and(|o| *o == "Descending");
        ordered = ordered.order_by(if descending { col(column).desc() } else { col(column).asc() });
    }
    let start = q.start_index.unwrap_or(0);
    let rows = ordered.order_by(Activity::id.desc()).offset(start).limit(q.limit.unwrap_or(100).min(500)).get().await?;
    let items: Vec<ActivityEntry> = rows.iter().map(|a| ActivityEntry { id: a.id, name: a.name.clone(), short_overview: a.short_overview.clone(), kind: a.kind.clone(), date: a.created_at.to_string(),
        severity: severity(&a.kind), user_id: a.user_id.unwrap_or_default().simple().to_string(), item_id: a.item_id.map(|i| i.simple().to_string()) }).collect();
    Ok(Json(Paged { items, total_record_count: total, start_index: start }))
}

#[laravel::query]
pub struct ActivityQuery {
    start_index: Option<u64>,
    limit: Option<u64>,
    has_user_id: Option<bool>,
    max_date: Option<String>,
    name: Option<String>,
    overview: Option<String>,
    short_overview: Option<String>,
    r#type: Option<String>,
    item_id: Option<String>,
    username: Option<String>,
    severity: Option<String>,
    sort_by: Option<String>,
    sort_order: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AuthProvider {
    name: &'static str,
    id: &'static str,
}

/// `GET /Auth/Providers` and `/Auth/PasswordResetProviders`: Jellyfin's built-in ones, the only kind we have.
pub async fn auth_providers(Authenticated(_): Authenticated<User>) -> Json<Vec<AuthProvider>> {
    Json(vec![AuthProvider { name: "Default", id: "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider" }])
}

pub async fn reset_providers(Authenticated(_): Authenticated<User>) -> Json<Vec<AuthProvider>> {
    Json(vec![AuthProvider { name: "Default Password Reset Provider", id: "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider" }])
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MetadataOptions {
    disabled_metadata_savers: Vec<String>,
    local_metadata_reader_order: Vec<String>,
    disabled_metadata_fetchers: Vec<String>,
    metadata_fetcher_order: Vec<String>,
    disabled_image_fetchers: Vec<String>,
    image_fetcher_order: Vec<String>,
}

/// `GET /System/Configuration/MetadataOptions/Default`: no fetchers or savers to order.
pub async fn metadata_options(Authenticated(_): Authenticated<User>) -> Json<MetadataOptions> {
    Json(MetadataOptions { disabled_metadata_savers: Vec::new(), local_metadata_reader_order: Vec::new(), disabled_metadata_fetchers: Vec::new(),
        metadata_fetcher_order: Vec::new(), disabled_image_fetchers: Vec::new(), image_fetcher_order: Vec::new() })
}

/// `GET /Library/PhysicalPaths`
pub async fn physical_paths(Authenticated(_): Authenticated<User>) -> laravel::Result<Json<Vec<String>>> {
    let libraries = Library::query().get().await?;
    Ok(Json(libraries.iter().flat_map(|l| l.paths.iter()).map(|p| format!("/media/{}", p.trim_matches('/'))).collect()))
}

#[laravel::query]
pub struct NewKey {
    app: Option<String>,
}

async fn keys() -> laravel::Result<Vec<Device>> {
    Device::query().filter(Device::api_key.is_not_null()).order_by(Device::created_at).get().await
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ApiKey {
    id: i64,
    access_token: Option<String>,
    app_name: String,
    date_created: String,
    date_last_activity: Option<String>,
}

/// `GET /Auth/Keys`: each key acts as the admin who created it.
pub async fn api_keys(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Paged<ApiKey>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let items: Vec<ApiKey> = keys().await?.iter().map(|d| ApiKey { id: d.id, access_token: d.api_key.as_deref().map(|k| k.to_string()), app_name: d.app_name.clone(),
        date_created: d.created_at.to_string(), date_last_activity: d.last_activity_at.map(|t| t.to_string()) }).collect();
    Ok(Json(Paged { total_record_count: items.len() as u64, start_index: 0, items }))
}

/// `POST /Auth/Keys?app=`
pub async fn api_key_store(Authenticated(me): Authenticated<User>, Query(q): Query<NewKey>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let app = q.app.filter(|a| !a.trim().is_empty()).or_abort(400)?;
    let key = laravel::str::random(32);
    create!(Device { user_id: me.id, access_token: auth::hash(&key), device_id: format!("api-key-{}", &key[..8]), device_name: &app, app_name: &app, app_version: "", api_key: key }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /Auth/Keys/{key}`
pub async fn api_key_destroy(Authenticated(me): Authenticated<User>, Params(key): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let device = keys().await?.into_iter().find(|d| d.api_key.as_deref().map(String::as_str) == Some(key.as_str())).or_abort(404)?;
    Device::query().filter(Device::id.eq(device.id)).delete().await?;
    Ok(StatusCode::NO_CONTENT)
}
