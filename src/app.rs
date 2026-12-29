use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

use crate::http::middleware::{self as own, HandleInertiaRequests, base_url};
use larafin_db::User;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(larafin_settings::SettingsServiceProvider);
            providers.add(larafin_db::DbServiceProvider);
            providers.add(larafin_search_index::SearchIndexServiceProvider);
            providers.add(larafin_smtp::SmtpServiceProvider);
            providers.add(larafin_accounts::AccountsServiceProvider);
            providers.add(larafin_export::ExportServiceProvider);
            providers.add(larafin_extensions::ExtensionsServiceProvider);
            providers.add(larafin_import::ImportServiceProvider);
            providers.add(larafin_item_query::ItemQueryServiceProvider);
            providers.add(larafin_jobs::JobsServiceProvider);
            providers.add(larafin_hls::HlsServiceProvider);
            providers.add(larafin_link::LinkServiceProvider);
            providers.add(larafin_live_tv::LiveTvServiceProvider);
            providers.add(larafin_metadata::MetadataServiceProvider);
            providers.add(larafin_monitor::MonitorServiceProvider);
            providers.add(larafin_preferences::PreferencesServiceProvider);
            providers.add(larafin_scan::ScanServiceProvider);
            providers.add(larafin_sockets::SocketsServiceProvider);
            providers.add(larafin_syncplay::SyncPlayServiceProvider);
            providers.add(larafin_youtube::YouTubeServiceProvider);
            providers.add(larafin_discovery::DiscoveryServiceProvider);
            providers.add(larafin_dlna::DlnaServiceProvider);
            providers.add(larafin_api_attachments::AttachmentsServiceProvider);
            providers.add(larafin_api_audio::AudioServiceProvider);
            providers.add(larafin_api_backup::BackupServiceProvider);
            providers.add(larafin_api_browse::BrowseServiceProvider);
            providers.add(larafin_api_collections::CollectionsServiceProvider);
            providers.add(larafin_api_dashboard::DashboardServiceProvider);
            providers.add(larafin_api_edit::EditServiceProvider);
            providers.add(larafin_api_extensions::ExtensionsApiServiceProvider);
            providers.add(larafin_api_extras::ExtrasServiceProvider);
            providers.add(larafin_api_images::ImagesServiceProvider);
            providers.add(larafin_api_items::ItemsServiceProvider);
            providers.add(larafin_api_libraries::LibrariesServiceProvider);
            providers.add(larafin_api_live_tv::LiveTvApiServiceProvider);
            providers.add(larafin_api_localization::LocalizationServiceProvider);
            providers.add(larafin_api_maintenance::MaintenanceServiceProvider);
            providers.add(larafin_api_media_segments::MediaSegmentsServiceProvider);
            providers.add(larafin_api_metadata::MetadataServiceProvider);
            providers.add(larafin_api_music::MusicServiceProvider);
            providers.add(larafin_api_password_reset::PasswordResetServiceProvider);
            providers.add(larafin_api_playback::PlaybackServiceProvider);
            providers.add(larafin_api_playlists::PlaylistsServiceProvider);
            providers.add(larafin_api_providers::ProvidersServiceProvider);
            providers.add(larafin_api_quick_connect::QuickConnectServiceProvider);
            providers.add(larafin_api_recommendations::RecommendationsServiceProvider);
            providers.add(larafin_api_recordings::RecordingsServiceProvider);
            providers.add(larafin_api_remote::RemoteServiceProvider);
            providers.add(larafin_api_remote_search::RemoteSearchServiceProvider);
            providers.add(larafin_api_shows::ShowsServiceProvider);
            providers.add(larafin_api_socket::SocketServiceProvider);
            providers.add(larafin_api_startup::StartupServiceProvider);
            providers.add(larafin_api_subtitles::SubtitlesServiceProvider);
            providers.add(larafin_api_syncplay::SyncPlayApiServiceProvider);
            providers.add(larafin_api_system::SystemServiceProvider);
            providers.add(larafin_api_tasks::TasksServiceProvider);
            providers.add(larafin_api_trickplay::TrickplayServiceProvider);
            providers.add(larafin_api_userdata::UserDataServiceProvider);
            providers.add(larafin_api_users::UsersServiceProvider);
            providers.add(larafin_api_versions::VersionsServiceProvider);
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_errors(crate::http::errors::configure)
        .with_routing(|routing, _| {
            routing
                .web(crate::routes::web::routes)
                // The API crates' routes sit at the root, as Jellyfin's.
                .api_prefix("")
                .channels(crate::routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.prepend(laravel::http::layer(tower::util::MapRequestLayer::new(larafin_casing::rewrite)));
            // API answers and pages leave compressed; media, images and the prebuilt assets keep their own encoding.
            middleware.prepend(laravel::http::layer(larafin_extensions::UnlessInProcess(CompressionLayer::new().compress_when(SizeAbove::new(1024).and(compressible)))));
            // Like Jellyfin, any host: clients reach the server by LAN address, name or proxy alike.
            // BaseUrl comes off first, so the case rewrite and the router see Jellyfin's paths.
            middleware.prepend(laravel::http::layer(larafin_extensions::UnlessInProcess(laravel::axum::middleware::from_fn(own::built_assets))));
            middleware.prepend(laravel::http::layer(tower::util::MapRequestLayer::new(base_url::strip)));
            middleware.trust_hosts(["*"]);
            // A reverse proxy on this machine or network terminates HTTPS: keep its scheme in redirects.
            // The dashboard's KnownProxies join them, read at boot as Jellyfin does.
            let local = ["127.0.0.0/8", "::1", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"].map(String::from);
            middleware.trust_proxies(local.into_iter().chain(larafin_preferences::known_proxies()));
            middleware.append(own::response_time::response_time);
            middleware.append(base_url::redirect);
            middleware.append(larafin_accounts::network);
            // Like Jellyfin, no X-Frame-Options: the webOS app shows the web pages inside its own frame.
            middleware.remove::<laravel::http::middleware::SecurityHeaders>();
            // Jellyfin keeps the spaces of a library name, which must then be refused: `name` and `newName` are not trimmed.
            middleware.replace(laravel::http::middleware::TrimStrings::except(["name", "newName"]));
            middleware.append(own::security_headers);
            middleware.append(own::search_commits);
            middleware.append(larafin_item_resources::content_language);
            middleware.append(larafin_item_resources::page_numbers);
            middleware.append(own::framed_cookies);
            middleware.append(larafin_json::negotiate);
            middleware.web(|web| {
                web.append(own::framed_token)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_ticks(|ticks, _| {
            ticks.every(10.seconds(), larafin_api_tasks::boot).name("startup-tasks").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_monitor::start).name("realtime-monitor").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_extensions::start).name("extensions").immediately().when(|host| host.is_server() || host.is_worker());
            ticks.every(1.minutes(), larafin_api_tasks::run_due).name("scheduled-tasks").when(|host| host.is_server());
            ticks.every(1.minutes(), larafin_api_remote::stop_inactive).name("inactive-sessions").when(|host| host.is_server());
            ticks.every(1.hours(), larafin_extensions::schedule).name("extension-tasks").when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_discovery::start).name("udp-discovery").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_dlna::start).name("dlna").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_live_tv::tick).name("live-recorder").immediately().when(|host| host.is_server());
            ticks.every(2.seconds(), larafin_scan::relay).name("library-notices").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), larafin_live_tv::reap).name("live-hls-reaper").when(|host| host.is_server());
        })
}

pub fn create() -> Application {
    configure().create()
}

/// JSON, HTML and HLS playlists: what the API, the pages and the playlists answer. Never video or audio.
fn compressible(_: http::StatusCode, _: http::Version, headers: &http::HeaderMap, _: &http::Extensions) -> bool {
    headers.get(http::header::CONTENT_TYPE).and_then(|t| t.to_str().ok()).is_some_and(|t| {
        t.starts_with("application/json")
            || t.starts_with("text/html")
            || t.starts_with("application/vnd.apple.mpegurl")
            || t.starts_with("application/x-mpegurl")
    })
}
