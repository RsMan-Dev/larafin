use http::StatusCode;
use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::config::server::Server;
use crate::jellyfin::VERSION;
use crate::jellyfin::case::snake;
use crate::jellyfin::pascal::{Pascal, Verbatim};
use crate::jobs::ScanLibrary;
use crate::models::{DisplayPreference, Library, User};
use crate::policies::AdminPolicy;

fn public_fields(server: &Server) -> Map<String, Value> {
    json!({
        "local_address": laravel::config().app.url,
        "server_name": server.name,
        "version": VERSION,
        "product_name": "Jellyfin Server",
        "operating_system": "",
        "id": server.id,
        "startup_wizard_completed": true,
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

/// The wizard runs until the first account exists.
pub async fn public_info(server: Section<Server>) -> laravel::Result<Json<Pascal<Map<String, Value>>>> {
    let mut fields = public_fields(&server);
    fields.insert("startup_wizard_completed".into(), json!(User::query().count().await? > 0));
    Ok(Json(Pascal(fields)))
}

pub async fn info(Authenticated(_): Authenticated<User>, server: Section<Server>) -> Json<Pascal<Map<String, Value>>> {
    let mut fields = public_fields(&server);
    fields.extend(
        json!({
            "operating_system_display_name": "",
            "has_pending_restart": false,
            "is_shutting_down": false,
            "supports_library_monitor": false,
            "web_socket_port_number": 8000,
            "can_self_restart": false,
            "can_launch_web_browser": false,
            "has_update_available": false,
            "completed_installations": [],
            "encoder_location": "System",
            "cast_receiver_applications": [{ "id": "F007D354", "name": "Stable" }, { "id": "6F511C87", "name": "Unstable" }],
            "system_architecture": std::env::consts::ARCH,
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
    );
    Json(Pascal(fields))
}

pub async fn ping() -> Json<&'static str> {
    Json("Jellyfin Server")
}

pub async fn endpoint(Authenticated(_): Authenticated<User>) -> Json<Pascal<Value>> {
    Json(Pascal(json!({ "is_local": true, "is_in_network": true })))
}

/// `GET /Branding/Configuration`: what the dashboard's branding page stored.
pub async fn branding(server: Section<Server>) -> laravel::Result<Json<Value>> {
    Ok(Json(super::dashboard::section("branding", &server).await?))
}

pub async fn css(server: Section<Server>) -> laravel::Result<impl IntoResponse> {
    let css = super::dashboard::section("branding", &server).await?["CustomCss"].as_str().unwrap_or_default().to_owned();
    Ok(([(http::header::CONTENT_TYPE, "text/css")], css))
}

pub async fn quick_connect_enabled() -> Json<bool> {
    Json(false)
}

pub async fn capabilities(Authenticated(_): Authenticated<User>) -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Lists we do not keep (cultures, countries, ratings, recommendations): empty.
pub async fn empty_list(Authenticated(_): Authenticated<User>) -> Json<Value> {
    Json(json!([]))
}

#[laravel::query]
pub struct BitrateQuery {
    size: Option<usize>,
}

/// `GET /playback/bitrate_test`: `size` bytes (at most 10 MB) the client times to estimate bandwidth.
pub async fn bitrate_test(Authenticated(_): Authenticated<User>, Query(query): Query<BitrateQuery>) -> Vec<u8> {
    vec![0; query.size.unwrap_or(102_400).min(10_000_000)]
}

/// Display preferences as sent to clients: snake_case fields, `custom_prefs` keys kept verbatim.
#[derive(Serialize)]
pub struct DisplayPrefs {
    #[serde(flatten)]
    fields: Map<String, Value>,
    custom_prefs: Verbatim<Value>,
}

#[laravel::query]
pub struct ClientFilter {
    client: Option<String>,
}

/// `GET /DisplayPreferences/{id}`: the stored preferences, or the defaults when none are stored.
pub async fn show_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>) -> laravel::Result<Json<Pascal<DisplayPrefs>>> {
    let client = filters.client.unwrap_or_else(|| "emby".into());
    let stored = DisplayPreference::first_where(DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client)).await?;
    let mut fields = json!({
        "sort_by": "SortName",
        "sort_order": "Ascending",
        "remember_indexing": false,
        "remember_sorting": false,
        "primary_image_height": 250,
        "primary_image_width": 250,
        "scroll_direction": "Horizontal",
        "show_backdrop": true,
        "show_sidebar": false,
        "custom_prefs": {},
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    if let Some(stored) = stored {
        fields.extend(stored.value.as_object().cloned().unwrap_or_default());
    }
    fields.insert("id".into(), json!(id));
    fields.insert("client".into(), json!(client));
    let custom_prefs = fields.remove("custom_prefs").unwrap_or_else(|| json!({}));
    Ok(Json(Pascal(DisplayPrefs { fields, custom_prefs: Verbatim(custom_prefs) })))
}

/// `POST /DisplayPreferences/{id}`: stores the body with its top-level keys in snake_case (upsert).
pub async fn update_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>, request: Request) -> laravel::Result<StatusCode> {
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
