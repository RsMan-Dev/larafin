use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};
// The linker drops a crate's service registrations unless the application refers to the crate.
use larafin_sockets as _;
use larafin_syncplay as _;
use tower_http::compression::predicate::{Predicate, SizeAbove};
use tower_http::compression::CompressionLayer;

use crate::http::middleware::{HandleInertiaRequests, framed_cookies, framed_token};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(larafin_settings::discover)
        .with_config(larafin_smtp::discover)
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_config(|config, _| {
            config.mail.add_mailer("smtp", laravel::config::mail::MailerConfig::custom("smtp"));
        })
        .with_services(|app| {
            // The framework looks for `#[singleton]` in this library alone: a crate that registers a service is named here.
            app.discover("larafin_sockets");
            app.discover("larafin_syncplay");
            app.search().extend("embedded", crate::search::engine);
            app.mail().extend("smtp", async |_, _| larafin_smtp::SmtpTransport::new(laravel::config().section::<larafin_smtp::Smtp>().clone()));
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_errors(crate::jellyfin::errors::configure)
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(crate::jellyfin::routes::routes)
                .api_prefix("")
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.prepend(laravel::http::layer(tower::util::MapRequestLayer::new(larafin_casing::rewrite)));
            // API answers and pages leave compressed; media, images and the prebuilt assets keep their own encoding.
            middleware.prepend(laravel::http::layer(crate::extensions::UnlessInProcess(CompressionLayer::new().compress_when(SizeAbove::new(1024).and(compressible)))));
            // Like Jellyfin, any host: clients reach the server by LAN address, name or proxy alike.
            // BaseUrl comes off first, so the case rewrite and the router see Jellyfin's paths.
            middleware.prepend(laravel::http::layer(crate::extensions::UnlessInProcess(laravel::axum::middleware::from_fn(crate::http::middleware::built_assets))));
            middleware.prepend(laravel::http::layer(tower::util::MapRequestLayer::new(crate::jellyfin::base_url::strip)));
            middleware.trust_hosts(["*"]);
            // A reverse proxy on this machine or network terminates HTTPS: keep its scheme in redirects.
            // The dashboard's KnownProxies join them, read at boot as Jellyfin does.
            let local = ["127.0.0.0/8", "::1", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"].map(String::from);
            middleware.trust_proxies(local.into_iter().chain(crate::jellyfin::access::known_proxies()));
            middleware.append(crate::jellyfin::response_time::response_time);
            middleware.append(crate::jellyfin::base_url::redirect);
            middleware.append(crate::jellyfin::access::network);
            // Like Jellyfin, no X-Frame-Options: the webOS app shows the web pages inside its own frame.
            middleware.remove::<laravel::http::middleware::SecurityHeaders>();
            // Jellyfin keeps the spaces of a library name, which must then be refused: `name` and `newName` are not trimmed.
            middleware.replace(laravel::http::middleware::TrimStrings::except(["name", "newName"]));
            middleware.append(crate::http::middleware::security_headers);
            middleware.append(crate::http::middleware::search_commits);
            middleware.append(crate::jellyfin::resources::content_language);
            middleware.append(crate::jellyfin::resources::page_numbers);
            middleware.append(framed_cookies);
            middleware.append(larafin_json::negotiate);
            middleware.web(|web| {
                web.append(framed_token)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_ticks(|ticks, _| {
            ticks.every(10.seconds(), crate::jellyfin::api::tasks::boot).name("startup-tasks").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::monitor::start).name("realtime-monitor").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::extensions::start).name("extensions").immediately().when(|host| host.is_server() || host.is_worker());
            ticks.every(1.minutes(), crate::jellyfin::api::tasks::run_due).name("scheduled-tasks").when(|host| host.is_server());
            ticks.every(1.minutes(), crate::jellyfin::api::remote::stop_inactive).name("inactive-sessions").when(|host| host.is_server());
            ticks.every(1.hours(), crate::extensions::schedule).name("extension-tasks").when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::discovery::start).name("udp-discovery").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::dlna::ssdp::start).name("dlna").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::live_tv::recorder::tick).name("live-recorder").immediately().when(|host| host.is_server());
            ticks.every(2.seconds(), crate::scan::relay).name("library-notices").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::live_tv::hls::reap).name("live-hls-reaper").when(|host| host.is_server());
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
