//! The server's information: its public face, what it runs on and where its files are, and the health and ping probes.

use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_json::Json;
use larafin_server_info::{PublicInfo, RECEIVERS, Receiver, public_info_of};
use larafin_settings::Server;

#[derive(Serialize, schemars::JsonSchema)]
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
    Ok(Json(public_info_of(&server, wizard_completed().await?)))
}

/// Clients ping this constantly: once an account exists, remembered for a minute instead of counting users each time.
async fn wizard_completed() -> laravel::Result<bool> {
    let memory = laravel::cache::store("memory")?;
    if memory.get::<bool>("jellyfin.wizard_completed").await?.unwrap_or(false) {
        return Ok(true);
    }
    let done = User::query().count().await? > 0;
    if done {
        memory.put("jellyfin.wizard_completed", true, 1.minutes()).await?;
    }
    Ok(done)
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
        supports_library_monitor: true,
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

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Endpoint {
    is_local: bool,
    is_in_network: bool,
}

pub async fn endpoint(Authenticated(_): Authenticated<User>) -> Json<Endpoint> {
    Json(Endpoint { is_local: true, is_in_network: true })
}

/// `GET /health`: the container probe Jellyfin's image runs, plain text like ASP.NET health checks.
pub async fn health() -> &'static str {
    "Healthy"
}

pub async fn ping() -> Json<&'static str> {
    Json("Jellyfin Server")
}

/// Lists we do not keep (cultures, countries, ratings, recommendations): empty.
pub async fn empty_list(Authenticated(_): Authenticated<User>) -> Json<Vec<String>> {
    Json(Vec::new())
}
