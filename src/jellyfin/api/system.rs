use http::StatusCode;
use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::config::server::Server;
use crate::jellyfin::VERSION;
use crate::jellyfin::case::snake;
use crate::jobs::ScanLibrary;
use crate::models::{DisplayPreference, Library, User};
use crate::policies::AdminPolicy;

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicInfo {
    pub(crate) local_address: String,
    pub(crate) server_name: String,
    version: &'static str,
    product_name: &'static str,
    operating_system: &'static str,
    pub(crate) id: String,
    startup_wizard_completed: bool,
}

pub fn public_info_of(server: &Server, startup_wizard_completed: bool) -> PublicInfo {
    PublicInfo {
        local_address: laravel::config().app.url.clone(),
        server_name: server.name.clone(),
        version: VERSION,
        product_name: "Jellyfin Server",
        operating_system: "",
        id: server.id.clone(),
        startup_wizard_completed,
    }
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "PascalCase")]
pub struct Receiver {
    pub id: &'static str,
    name: &'static str,
}

pub const RECEIVERS: [Receiver; 2] = [Receiver { id: "F007D354", name: "Stable" }, Receiver { id: "6F511C87", name: "Unstable" }];

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Info {
    #[serde(flatten)]
    public: PublicInfo,
    operating_system_display_name: &'static str,
    has_pending_restart: bool,
    is_shutting_down: bool,
    supports_library_monitor: bool,
    web_socket_port_number: u16,
    can_self_restart: bool,
    can_launch_web_browser: bool,
    has_update_available: bool,
    completed_installations: Vec<String>,
    encoder_location: &'static str,
    cast_receiver_applications: Vec<Receiver>,
    system_architecture: &'static str,
    program_data_path: String,
    web_path: String,
    items_by_name_path: String,
    cache_path: String,
    log_path: String,
    internal_metadata_path: String,
    transcoding_temp_path: String,
}

/// The wizard runs until the first account exists.
pub async fn public_info(server: Section<Server>) -> laravel::Result<Json<PublicInfo>> {
    Ok(Json(public_info_of(&server, User::query().count().await? > 0)))
}

pub async fn info(Authenticated(_): Authenticated<User>, server: Section<Server>) -> Json<Info> {
    let app = &laravel::config().app;
    // Everything Jellyfin splits into data, cache and metadata folders lives in our storage disk.
    let data = app.storage_path("app").display().to_string();
    Json(Info {
        public: public_info_of(&server, true),
        operating_system_display_name: "",
        has_pending_restart: false,
        is_shutting_down: false,
        supports_library_monitor: false,
        web_socket_port_number: 8000,
        can_self_restart: false,
        can_launch_web_browser: false,
        has_update_available: false,
        completed_installations: Vec::new(),
        encoder_location: "System",
        cast_receiver_applications: RECEIVERS.to_vec(),
        system_architecture: std::env::consts::ARCH,
        program_data_path: data.clone(),
        web_path: app.public_path("build").display().to_string(),
        items_by_name_path: data.clone(),
        cache_path: data.clone(),
        log_path: app.storage_path("logs").display().to_string(),
        internal_metadata_path: data,
        transcoding_temp_path: std::env::temp_dir().display().to_string(),
    })
}

#[derive(Serialize)]
pub struct WebManifest {
    name: &'static str,
    short_name: &'static str,
    /// Relative to `/web/`, where our home page answers: an empty value opens it.
    start_url: &'static str,
    display: &'static str,
}

/// `GET /web/manifest.json`: the fields of jellyfin-web's manifest that clients read.
pub async fn web_manifest() -> Json<WebManifest> {
    Json(WebManifest { name: "Jellyfin", short_name: "Jellyfin", start_url: "", display: "standalone" })
}

/// `GET /health`: the container probe Jellyfin's image runs, plain text like ASP.NET health checks.
pub async fn health() -> &'static str {
    "Healthy"
}

pub async fn ping() -> Json<&'static str> {
    Json("Jellyfin Server")
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Endpoint {
    is_local: bool,
    is_in_network: bool,
}

pub async fn endpoint(Authenticated(_): Authenticated<User>) -> Json<Endpoint> {
    Json(Endpoint { is_local: true, is_in_network: true })
}

/// `GET /Branding/Configuration`: what the dashboard's branding page stored.
// Value: a dashboard configuration section, stored and returned with Jellyfin's keys as sent.
pub async fn branding(server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(super::dashboard::section("branding", &server).await?))
}

pub async fn css(server: Section<Server>) -> laravel::Result<impl IntoResponse> {
    let css = super::dashboard::section("branding", &server).await?["CustomCss"].as_str().unwrap_or_default().to_owned();
    Ok(([(http::header::CONTENT_TYPE, "text/css")], css))
}

/// Lists we do not keep (cultures, countries, ratings, recommendations): empty.
pub async fn empty_list(Authenticated(_): Authenticated<User>) -> Json<Vec<String>> {
    Json(Vec::new())
}

#[laravel::query]
pub struct BitrateQuery {
    size: Option<usize>,
}

/// `GET /playback/bitrate_test`: `size` bytes (at most 10 MB) the client times to estimate bandwidth.
pub async fn bitrate_test(Authenticated(_): Authenticated<User>, Query(query): Query<BitrateQuery>) -> Vec<u8> {
    let size = query.size.unwrap_or(102_400).min(10_000_000);
    // Random bytes as Jellyfin sends: a proxy that compresses would make zeros look fast.
    (0..size.div_ceil(16)).flat_map(|_| *laravel::str::uuid().as_bytes()).take(size).collect()
}

/// Display preferences as sent to clients; stored values are read back in snake_case.
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all(serialize = "PascalCase"))]
pub struct DisplayPrefs {
    id: String,
    client: String,
    sort_by: String,
    sort_order: String,
    remember_indexing: bool,
    remember_sorting: bool,
    primary_image_height: i64,
    primary_image_width: i64,
    scroll_direction: String,
    show_backdrop: bool,
    show_sidebar: bool,
    custom_prefs: BTreeMap<String, Option<String>>,
}

impl Default for DisplayPrefs {
    fn default() -> Self {
        Self { id: String::new(), client: String::new(), sort_by: "SortName".into(), sort_order: "Ascending".into(), remember_indexing: false, remember_sorting: false,
            primary_image_height: 250, primary_image_width: 250, scroll_direction: "Horizontal".into(), show_backdrop: true, show_sidebar: false, custom_prefs: BTreeMap::new() }
    }
}

#[laravel::query]
pub struct ClientFilter {
    client: Option<String>,
}

/// `GET /DisplayPreferences/{id}`: the stored preferences, or the defaults when none are stored.
pub async fn show_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>) -> laravel::Result<Json<DisplayPrefs>> {
    let client = filters.client.unwrap_or_else(|| "emby".into());
    let stored = DisplayPreference::first_where(DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client)).await?;
    let mut prefs: DisplayPrefs = stored.and_then(|s| serde_json::from_value(s.value).ok()).unwrap_or_default();
    prefs.id = id;
    prefs.client = client;
    Ok(Json(prefs))
}

/// `POST /DisplayPreferences/{id}`: stores the body with its top-level keys in snake_case (upsert).
pub async fn update_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>, request: Request) -> laravel::Result<StatusCode> {
    // Value: custom preferences are free-form, each client stores its own keys.
    let body: Value = request.json()?;
    let Some(body) = body.as_object() else { return Err(laravel::abort(400)) };
    let value = Value::Object(body.iter().map(|(k, v)| (snake(k), v.clone())).collect());
    let client = filters.client.unwrap_or_else(|| "emby".into());
    DisplayPreference::update_or_create(
        DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client),
        create!(DisplayPreference { value, .. }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Library/Refresh`: queues a scan of every library, for administrators.
pub async fn refresh_libraries(user: Authenticated<User>) -> laravel::Result<StatusCode> {
    user.authorize(AdminPolicy::manage, ()).await?;
    for library in Library::query().get().await? {
        ScanLibrary { library_id: library.id }.dispatch().await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
