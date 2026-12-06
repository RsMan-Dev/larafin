use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::http::middleware::{HandleInertiaRequests, example_middleware, framed_cookies};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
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
            middleware.prepend(laravel::http::layer(tower::util::MapRequestLayer::new(crate::jellyfin::case::rewrite)));
            // Like Jellyfin, any host: clients reach the server by LAN address, name or proxy alike.
            middleware.trust_hosts(["*"]);
            // A reverse proxy on this machine or network terminates HTTPS: keep its scheme in redirects.
            middleware.trust_proxies(["127.0.0.0/8", "::1", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"]);
            // Like Jellyfin, no X-Frame-Options: the webOS app shows the web pages inside its own frame.
            middleware.remove::<laravel::http::middleware::SecurityHeaders>();
            middleware.append(crate::jellyfin::resources::content_language);
            middleware.append(crate::jellyfin::resources::page_numbers);
            middleware.append(framed_cookies);
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(example_middleware);
            });
        })
        .with_ticks(|ticks, _| {
            ticks.every(10.seconds(), crate::jellyfin::api::tasks::boot).name("startup-tasks").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::monitor::start).name("realtime-monitor").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::discovery::start).name("udp-discovery").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::live_tv::recorder::tick).name("live-recorder").immediately().when(|host| host.is_server());
            ticks.every(10.seconds(), crate::jellyfin::live_tv::hls::reap).name("live-hls-reaper").when(|host| host.is_server());
        })
}

pub fn create() -> Application {
    configure().create()
}
