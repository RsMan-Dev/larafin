use laravel::validation::Valid;
use crate::jellyfin::defaults;
use laravel::http::NoContent;
use laravel::config::Section;
use laravel::model::create;
use crate::openapi::UseApi;
use crate::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::config::server::{Server, server_id};
use crate::jellyfin::configuration::{ScrollDirection, SortOrder};
use crate::jellyfin::VERSION;
use crate::jellyfin::case::snake;
use crate::jellyfin::media;
use crate::jobs::scan_library;
use crate::models::{DisplayPreference, Library, User};
use crate::policies::AdminPolicy;

#[derive(Serialize, schemars::JsonSchema)]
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
        id: server_id().to_owned(),
        startup_wizard_completed,
    }
}

#[derive(Serialize, Clone, Copy, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Receiver {
    pub id: &'static str,
    name: &'static str,
}

pub const RECEIVERS: [Receiver; 2] = [Receiver { id: "F007D354", name: "Stable" }, Receiver { id: "6F511C87", name: "Unstable" }];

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

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Endpoint {
    is_local: bool,
    is_in_network: bool,
}

pub async fn endpoint(Authenticated(_): Authenticated<User>) -> Json<Endpoint> {
    Json(Endpoint { is_local: true, is_in_network: true })
}

/// `GET /Branding/Configuration`: what the dashboard's branding page stored.
pub async fn branding(server: Section<Server>) -> laravel::Result<Json<crate::jellyfin::configuration::BrandingOptionsDto>> {
    Ok(Json(serde_json::from_value(super::dashboard::section("branding", &server).await?)?))
}

pub async fn css(server: Section<Server>) -> laravel::Result<UseApi<Response, media::Css>> {
    let css = super::dashboard::section("branding", &server).await?["CustomCss"].as_str().unwrap_or_default().to_owned();
    Ok(([(http::header::CONTENT_TYPE, "text/css")], css).into_response().into())
}

/// Lists we do not keep (cultures, countries, ratings, recommendations): empty.
pub async fn empty_list(Authenticated(_): Authenticated<User>) -> Json<Vec<String>> {
    Json(Vec::new())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitrateQuery {
    #[serde(default = "defaults::size::<102_400>")]
    size: usize,
}

/// Random bytes as Jellyfin sends: a proxy that compresses would make zeros look fast. Built once at the largest size,
/// not 1 MB repeated: a compressor's window would still find the repeats.
static BITRATE_BYTES: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| random_bytes(BITRATE_CACHED));
/// Sizes up to this one are cut from the buffer kept in memory; larger ones are drawn per request.
const BITRATE_CACHED: usize = 10_000_000;

fn random_bytes(size: usize) -> Vec<u8> {
    (0..size.div_ceil(16)).flat_map(|_| *laravel::str::uuid().as_bytes()).take(size).collect()
}

/// `GET /playback/bitrate_test`: `size` bytes (1 to 100 MB, as Jellyfin) the client times to estimate bandwidth.
pub async fn bitrate_test(Authenticated(_): Authenticated<User>, Query(query): Query<BitrateQuery>) -> laravel::Result<Vec<u8>> {
    let size = (1..=100_000_000).contains(&query.size).then_some(query.size).or_abort(400)?;
    Ok(if size <= BITRATE_CACHED { BITRATE_BYTES[..size].to_vec() } else { random_bytes(size) })
}

/// Display preferences as sent to clients; stored values are read back in snake_case.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all(serialize = "PascalCase"))]
#[schemars(rename_all = "PascalCase")]
pub struct DisplayPrefs {
    id: String,
    client: String,
    sort_by: String,
    sort_order: SortOrder,
    remember_indexing: bool,
    remember_sorting: bool,
    primary_image_height: i64,
    primary_image_width: i64,
    scroll_direction: ScrollDirection,
    show_backdrop: bool,
    show_sidebar: bool,
    custom_prefs: BTreeMap<String, Option<String>>,
}

impl Default for DisplayPrefs {
    fn default() -> Self {
        Self { id: String::new(), client: String::new(), sort_by: "SortName".into(), sort_order: SortOrder::Ascending, remember_indexing: false, remember_sorting: false,
            primary_image_height: 250, primary_image_width: 250, scroll_direction: ScrollDirection::Horizontal, show_backdrop: true, show_sidebar: false, custom_prefs: BTreeMap::new() }
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientFilter {
    client: Option<String>,
}

impl ClientFilter {
    pub fn of(client: &str) -> Self {
        ClientFilter { client: Some(client.into()) }
    }
}

/// `GET /DisplayPreferences/{id}?client=`: a missing `client` is a 400 as Jellyfin's `[Required]`; the stored preferences, or the defaults when none are stored.
pub async fn show_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>) -> laravel::Result<Json<DisplayPrefs>> {
    let client = filters.client.or_abort(400)?;
    let stored = DisplayPreference::first_where(DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client)).await?;
    let read = stored.map(|s| serde_json::from_value::<DisplayPrefs>(s.value).inspect_err(|e| tracing::warn!(error = %e, key = %id, "unreadable display preferences, defaults shown")));
    let saved = matches!(read, Some(Ok(_)));
    let mut prefs = read.and_then(Result::ok).unwrap_or_default();
    custom_defaults(&mut prefs.custom_prefs, saved);
    // Jellyfin answers the Guid of the id: itself when it is one, else the MD5 of the text.
    prefs.id = crate::jellyfin::resources::parse_id(&id).unwrap_or_else(|| crate::jellyfin::name_id::guid(&id)).to_string();
    prefs.client = client;
    Ok(Json(prefs))
}

/// A column Jellyfin stores as sent: a null the client sent stays null, a key it left out becomes empty once saved.
fn stored_or_empty(prefs: &BTreeMap<String, Option<String>>, key: &str, saved: bool) -> Option<String> {
    prefs.get(key).cloned().unwrap_or_else(|| saved.then(String::new))
}

/// The keys Jellyfin keeps in columns, always sent: a new entity's defaults, or the values a save without them leaves.
fn custom_defaults(prefs: &mut BTreeMap<String, Option<String>>, saved: bool) {
    let value = |key: &str| prefs.get(key).cloned().flatten().filter(|v| !v.is_empty());
    let overlay = value("enableNextVideoInfoOverlay").map_or(saved, |v| !v.eq_ignore_ascii_case("false"));
    let chromecast = value("chromecastVersion").filter(|v| v.eq_ignore_ascii_case("unstable")).map_or("stable", |_| "unstable");
    let (forward, back) = if saved { ("15000", "15000") } else { ("30000", "10000") };
    let fixed = [
        ("chromecastVersion", Some(chromecast.to_owned())),
        ("skipForwardLength", Some(value("skipForwardLength").unwrap_or_else(|| forward.into()))),
        ("skipBackLength", Some(value("skipBackLength").unwrap_or_else(|| back.into()))),
        ("enableNextVideoInfoOverlay", Some(if overlay { "True" } else { "False" }.to_owned())),
        ("tvhome", stored_or_empty(prefs, "tvhome", saved)),
        ("dashboardTheme", stored_or_empty(prefs, "dashboardTheme", saved)),
    ];
    for (key, v) in fixed {
        prefs.insert(key.to_owned(), v);
    }
}

/// `POST /DisplayPreferences/{id}`: stores the body with its top-level keys in snake_case (upsert).
pub async fn update_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>, Valid(body): Valid<crate::jellyfin::configuration::DisplayPreferencesDto>) -> laravel::Result<NoContent> {
    let Value::Object(sent) = super::dashboard::sent(body)? else { unreachable!("a struct serializes to an object") };
    let value = Value::Object(sent.into_iter().map(|(k, v)| (snake(&k), v)).collect());
    let client = filters.client.or_abort(400)?;
    DisplayPreference::update_or_create(
        DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client),
        create!(DisplayPreference { value, .. }),
    )
    .await?;
    Ok(NoContent)
}

/// `POST /Library/Refresh`: queues a scan of every library, for administrators.
pub async fn refresh_libraries(user: Authenticated<User>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    for library in Library::query().get().await? {
        scan_library::dispatch_once(library.id).await?;
    }
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalIds {
    tvdb_id: Option<String>,
    tmdb_id: Option<String>,
    imdb_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MediaUpdates {
    updates: Vec<MediaUpdate>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaUpdate {
    path: Option<String>,
}

/// `POST /Library/Series/Added|Updated`: rescans the libraries holding the show with this TVDB id.
pub async fn series_updated(Authenticated(_): Authenticated<User>, Query(q): Query<ExternalIds>) -> laravel::Result<NoContent> {
    rescan_matching("Series", &[("Tvdb", q.tvdb_id)]).await
}

/// `POST /Library/Movies/Added|Updated`: IMDb id first, else TMDb id, as Jellyfin.
pub async fn movies_updated(Authenticated(_): Authenticated<User>, Query(q): Query<ExternalIds>) -> laravel::Result<NoContent> {
    let imdb = q.imdb_id.filter(|v| !v.trim().is_empty());
    let by = if imdb.is_some() { ("Imdb", imdb) } else { ("Tmdb", q.tmdb_id) };
    rescan_matching("Movie", &[by]).await
}

/// `POST /Library/Media/Updated`: rescans the libraries holding each reported path.
pub async fn media_updated(Authenticated(_): Authenticated<User>, Valid(body): Valid<MediaUpdates>) -> laravel::Result<NoContent> {
    let paths = body.updates.into_iter().map(|u| u.path.or_abort(400)).collect::<laravel::Result<Vec<_>>>()?;
    rescan_paths(&paths).await
}

async fn rescan_matching(kind: &str, ids: &[(&str, Option<String>)]) -> laravel::Result<NoContent> {
    let [(provider, Some(id))] = ids else { return Ok(NoContent) };
    if id.trim().is_empty() {
        return Ok(NoContent);
    }
    let paths = crate::models::Item::query().filter(crate::models::Item::kind.eq(kind)).get().await?.into_iter()
        .filter(|i| i.provider_ids.as_ref().and_then(|p| p.get(*provider)).is_some_and(|v| v.eq_ignore_ascii_case(id)))
        .filter_map(|i| i.path)
        .collect::<Vec<_>>();
    rescan_paths(&paths).await
}

async fn rescan_paths(paths: &[String]) -> laravel::Result<NoContent> {
    for library in Library::query().get().await? {
        if paths.iter().any(|p| library.paths.iter().any(|root| std::path::Path::new(p).starts_with(root))) {
            scan_library::dispatch_once(library.id).await?;
        }
    }
    Ok(NoContent)
}
