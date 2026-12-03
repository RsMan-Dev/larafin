//! The server side of jellyfin-web's dashboard: settings, sessions, devices, tasks, storage.
//! Settings we do not act on are stored on the local disk as sent and read back.

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::model::create;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::auth;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::socket;
use crate::jobs::{GenerateTrickplay, ScanLibrary};
use crate::models::{Activity, Device, Item, Library, User};
use crate::policies::AdminPolicy;

/// Jellyfin 10.11's defaults for the fields the dashboard pages read; keys as Jellyfin writes them.
fn defaults(key: &str, server: &Server) -> Value {
    let all: Value = serde_json::from_str(include_str!("../../../resources/jellyfin/configuration.json")).expect("valid defaults");
    let mut out = all.get(key).cloned().unwrap_or_else(|| json!({}));
    if key == "system" {
        out["ServerName"] = json!(server.name);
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
pub async fn section(key: &str, server: &Server) -> laravel::Result<Value> {
    let mut out = defaults(&key.to_ascii_lowercase(), server);
    let disk = storage::disk("local")?;
    let file = file(key)?;
    if disk.exists(&file).await? {
        let stored: Value = disk.json(&file).await?;
        for (k, v) in stored.as_object().into_iter().flatten() {
            out[k] = v.clone();
        }
    }
    Ok(out)
}

/// `GET /System/Configuration`: keys are Jellyfin's, sent as stored.
pub async fn show(Authenticated(_): Authenticated<User>, server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(section("system", &server).await?))
}

/// `GET /System/Configuration/{key}`
pub async fn show_named(Authenticated(_): Authenticated<User>, Params(key): Params<String>, server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(section(&key, &server).await?))
}

async fn store(me: &User, key: &str, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: Value = request.parse()?;
    if !body.is_object() {
        return Err(laravel::abort(400));
    }
    save(key, &body).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn save(key: &str, body: &Value) -> laravel::Result<()> {
    storage::disk("local")?.put(&file(key)?, serde_json::to_vec(body)?).await?;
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

#[laravel::query]
pub struct Recent {
    active_within_seconds: Option<i64>,
    id: Option<String>,
}

/// Devices with the name of their user, most recent first.
async fn devices() -> laravel::Result<Vec<(Device, String)>> {
    let users: std::collections::HashMap<_, _> = User::query().get().await?.into_iter().map(|u| (u.id, u.name)).collect();
    let mut devices = Device::query().filter(Device::api_key.is_null()).get().await?;
    devices.sort_by_key(|d| std::cmp::Reverse(d.last_activity_at.unwrap_or(d.created_at)));
    Ok(devices.into_iter().map(|d| { let name = users.get(&d.user_id).cloned().unwrap_or_default(); (d, name) }).collect())
}

/// `GET /Sessions`: one session per signed-in device; we keep no playback state for remote control.
pub async fn sessions(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    Ok(Json(Pascal(session_list(&me, q.active_within_seconds, &server).await?)))
}

/// The sessions `me` may see, snake_case; the socket pushes the same list to the dashboard.
pub async fn session_list(me: &User, active_within_seconds: Option<i64>, server: &Server) -> laravel::Result<Value> {
    let now = laravel::now().timestamp().as_second();
    let admin = AdminPolicy::manage(me);
    let list: Vec<Value> = devices().await?.into_iter()
        .filter(|(d, _)| admin || d.user_id == me.id)
        .filter(|(d, _)| active_within_seconds.is_none_or(|s| d.last_activity_at.is_some_and(|t| now - t.as_second() <= s)))
        .map(|(d, user)| json!({
            "id": d.id.to_string(), "user_id": d.user_id.simple().to_string(), "user_name": user, "client": d.app_name, "device_name": d.device_name,
            "device_id": d.device_id, "application_version": d.app_version, "last_activity_date": date(d.last_activity_at), "server_id": server.id,
            "is_active": true, "supports_media_control": socket::connected(d.id), "supports_remote_control": socket::connected(d.id), "has_custom_device_name": false,
            "play_state": { "can_seek": false, "is_paused": false, "is_muted": false, "repeat_mode": "RepeatNone", "playback_order": "Default" },
            "capabilities": { "playable_media_types": [], "supported_commands": [], "supports_media_control": false, "supports_persistent_identifier": true },
            "additional_users": [], "now_playing_queue": [], "now_playing_queue_full_items": [], "playable_media_types": [], "supported_commands": [],
        }))
        .collect();
    Ok(json!(list))
}

fn device_dto(d: &Device, user: &str) -> Value {
    json!({ "id": d.device_id, "name": d.device_name, "app_name": d.app_name, "app_version": d.app_version, "last_user_name": user,
        "last_user_id": d.user_id.simple().to_string(), "date_last_activity": date(d.last_activity_at.or(Some(d.created_at))),
        "capabilities": { "playable_media_types": [], "supported_commands": [], "supports_media_control": false, "supports_persistent_identifier": true } })
}

/// `GET /Devices`: one entry per device id, its latest sign-in.
pub async fn device_index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut seen = std::collections::HashSet::new();
    let items: Vec<Value> = devices().await?.iter().filter(|(d, _)| seen.insert(d.device_id.clone())).map(|(d, u)| device_dto(d, u)).collect();
    Ok(Json(Pascal(json!({ "items": items, "total_record_count": items.len(), "start_index": 0 }))))
}

/// `GET /Devices/Info?id=`
pub async fn device_info(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let (d, user) = devices().await?.into_iter().find(|(d, _)| d.device_id == id).or_abort(404)?;
    Ok(Json(Pascal(device_dto(&d, &user))))
}

/// `GET /Devices/Options?id=`: no custom names, the device's own is shown.
pub async fn device_options(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(Pascal(json!({ "device_id": q.id, "custom_name": null }))))
}

/// `DELETE /Devices?id=`: signs the device out.
pub async fn device_destroy(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Device::query().filter(Device::device_id.eq(q.id.or_abort(400)?)).delete().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The one task we run: scanning every library, `Running` while scan jobs wait in the queue.
async fn task(id: &str) -> laravel::Result<Value> {
    let (name, key, job, description) = match id {
        "scan" => ("Scan Media Library", "RefreshLibrary", "ScanLibrary", "Scans the library folders for new and removed files."),
        "trickplay" => ("Generate Trickplay Images", "RefreshTrickplayImages", "GenerateTrickplay", "Makes the seek thumbnails of videos that have none."),
        _ => return Err(laravel::abort(404)),
    };
    let queued = db::table("jobs").filter(col("payload").contains(job)).count().await?;
    Ok(json!({ "name": name, "state": if queued > 0 { "Running" } else { "Idle" }, "id": id, "key": key,
        "category": "Library", "description": description, "is_hidden": false, "is_enabled": true, "triggers": [] }))
}

/// `GET /ScheduledTasks`
pub async fn tasks(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(Pascal(json!([task("scan").await?, task("trickplay").await?]))))
}

/// `GET /ScheduledTasks/{id}`
pub async fn task_show(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(Pascal(task(&id).await?)))
}

/// `POST /ScheduledTasks/Running/{id}`
pub async fn task_run(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    match id.as_str() {
        "scan" => {
            for library in Library::query().get().await? {
                ScanLibrary { library_id: library.id }.dispatch().await?;
            }
        }
        "trickplay" => {
            for item in Item::query().filter(Item::runtime_seconds.gt(0)).get().await? {
                if item.media.as_ref().is_some_and(|m| m.get("trickplay").is_none()) {
                    GenerateTrickplay { item_id: item.id }.dispatch().await?;
                }
            }
        }
        _ => return Err(laravel::abort(404)),
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Free and used bytes of the filesystem holding `path`, by `df`.
async fn space(path: &str) -> (i64, i64) {
    let out = Process::new(["df", "-B1", "--output=avail,used", path]).timeout(10.seconds()).run().await.ok().filter(|r| r.successful());
    let numbers: Vec<i64> = out.map(|r| r.output().split_whitespace().filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    (numbers.first().copied().unwrap_or(-1), numbers.get(1).copied().unwrap_or(-1))
}

/// `GET /System/Info/Storage`
pub async fn storage_info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let folder = |path: String, (free, used): (i64, i64)| json!({ "path": path, "free_space": free, "used_space": used, "storage_type": null, "device_id": null });
    let local = laravel::config().section::<laravel::config::app::App>().base_path.join("storage").to_string_lossy().into_owned();
    let program = folder(local.clone(), space(&local).await);
    let mut libraries = Vec::new();
    for library in Library::query().order_by(Library::name).get().await? {
        let mut folders = Vec::new();
        for p in library.paths.as_array().into_iter().flatten().filter_map(Value::as_str) {
            folders.push(folder(format!("/media/{}", p.trim_matches('/')), space(&crate::models::media_file(p)?.to_string_lossy()).await));
        }
        libraries.push(json!({ "id": library.id.simple().to_string(), "name": library.name, "folders": folders }));
    }
    Ok(Json(Pascal(json!({ "program_data_folder": program, "web_folder": program, "image_cache_folder": program, "cache_folder": program,
        "log_folder": program, "internal_metadata_folder": program, "transcoding_temp_folder": program, "libraries": libraries }))))
}

/// `GET /System/Logs`: logs go to stderr, there are no log files to list.
pub async fn logs(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(Vec::new()))
}

/// `GET /System/ActivityLog/Entries`
// shortcut: logs sign-ins, new users and playback starts only; add other events where an admin misses them.
pub async fn activity(Authenticated(me): Authenticated<User>, Query(q): Query<ActivityQuery>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let query = match q.has_user_id {
        Some(true) => Activity::query().filter(Activity::user_id.is_not_null()),
        Some(false) => Activity::query().filter(Activity::user_id.is_null()),
        None => Activity::query(),
    };
    let total = query.clone().count().await?;
    let rows = query.order_by(Activity::id.desc()).offset(q.start_index.unwrap_or(0)).limit(q.limit.unwrap_or(100).min(500)).get().await?;
    let items: Vec<Value> = rows.iter().map(|a| json!({ "id": a.id, "name": a.name, "type": a.kind, "date": a.created_at.to_string(), "severity": "Information",
        "user_id": a.user_id.map(|u| u.simple().to_string()), "item_id": a.item_id.map(|i| i.simple().to_string()) })).collect();
    Ok(Json(Pascal(json!({ "items": items, "total_record_count": total, "start_index": q.start_index.unwrap_or(0) }))))
}

#[laravel::query]
pub struct ActivityQuery {
    start_index: Option<u64>,
    limit: Option<u64>,
    has_user_id: Option<bool>,
}

/// `GET /Auth/Providers` and `/Auth/PasswordResetProviders`: Jellyfin's built-in ones, the only kind we have.
pub async fn auth_providers(Authenticated(_): Authenticated<User>) -> Json<Pascal<Value>> {
    Json(Pascal(json!([{ "name": "Default", "id": "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider" }])))
}

pub async fn reset_providers(Authenticated(_): Authenticated<User>) -> Json<Pascal<Value>> {
    Json(Pascal(json!([{ "name": "Default", "id": "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider" }])))
}

/// `GET /System/Configuration/MetadataOptions/Default`: no fetchers or savers to order.
pub async fn metadata_options(Authenticated(_): Authenticated<User>) -> Json<Pascal<Value>> {
    Json(Pascal(json!({ "item_type": "", "disabled_metadata_savers": [], "local_metadata_reader_order": [], "disabled_metadata_fetchers": [],
        "metadata_fetcher_order": [], "disabled_image_fetchers": [], "image_fetcher_order": [] })))
}

/// `GET /Library/PhysicalPaths`
pub async fn physical_paths(Authenticated(_): Authenticated<User>) -> laravel::Result<Json<Vec<String>>> {
    let libraries = Library::query().get().await?;
    Ok(Json(libraries.iter().flat_map(|l| l.paths.as_array().cloned().unwrap_or_default()).filter_map(|p| Some(format!("/media/{}", p.as_str()?.trim_matches('/')))).collect()))
}

#[laravel::query]
pub struct NewKey {
    app: Option<String>,
}

async fn keys() -> laravel::Result<Vec<Device>> {
    Device::query().filter(Device::api_key.is_not_null()).order_by(Device::created_at).get().await
}

/// `GET /Auth/Keys`: each key acts as the admin who created it.
pub async fn api_keys(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Pascal<Value>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let items: Vec<Value> = keys().await?.iter().map(|d| json!({ "id": d.id, "access_token": d.api_key.as_deref(), "app_name": d.app_name,
        "date_created": d.created_at.to_string(), "date_last_activity": d.last_activity_at.map(|t| t.to_string()) })).collect();
    Ok(Json(Pascal(json!({ "items": items, "total_record_count": items.len(), "start_index": 0 }))))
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
