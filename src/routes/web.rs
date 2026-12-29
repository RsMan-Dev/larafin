use laravel::auth::Authenticate;
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;

pub fn routes(route: &mut Router) {
    route.get("/", async || Redirect::to("/web"));
    // The Jellyfin webOS and Tizen apps open the web client at /web/index.html.
    route.get("/web/index.html", async || Redirect::to("/web"));
    route.get("/web/wizard/{step}", crate::http::handlers::web::wizard);
    route.middleware(crate::http::handlers::web::to_wizard).group(|route| {
    route.get("/web/login", crate::http::handlers::web::show_login);
    route.post("/web/login", crate::http::handlers::web::login).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.post("/web/login/quick", crate::http::handlers::web::quick_login).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.get("/web/login/{id}/{*path}", larafin_api_extensions::login).middleware(Throttle::per_minute(30).bucket("sign-in"));
    route.get("/web/forgotpasswordpin", crate::http::handlers::web::forgot_password);
    route.middleware(Authenticate).middleware(crate::http::handlers::web::still_allowed).group(|route| {
        route.post("/web/logout", crate::http::handlers::web::logout);
        route.get("/web", crate::http::handlers::web::home);
        route.get("/web/libraries/{id}", crate::http::handlers::web::library);
        route.get("/web/items/{id}", crate::http::handlers::web::item);
        route.get("/web/items/{id}/play", crate::http::handlers::web::player);
        route.get("/web/items/{id}/slideshow", crate::http::handlers::web::slideshow);
        route.get("/web/items/{id}/read", crate::http::handlers::web::reader);
        route.get("/web/items/{id}/stream", crate::http::handlers::web::stream);
        route.get("/web/items/{id}/hls/main.m3u8", crate::http::handlers::web::playlist);
        route.get("/web/items/{id}/hls/{n}", crate::http::handlers::web::segment);
        route.get("/web/items/{id}/live.m3u8", crate::http::handlers::web::live_playlist);
        route.get("/web/items/{id}/hls/live/{n}", crate::http::handlers::web::live_segment);
        route.post("/web/items/{id}/progress", crate::http::handlers::web::progress);
        route.get("/web/search", crate::http::handlers::web::search);
        route.get("/web/extensions/{id}/{*path}", crate::http::handlers::web::extension);
        // `{*path}` needs a segment: the page's own address, `/web/extensions/{id}/`, has none.
        route.get("/web/extensions/{id}/", crate::http::handlers::web::extension_home);
        route.get("/web/queue", crate::http::handlers::web::queue);
        route.get("/web/lyrics", crate::http::handlers::web::lyrics);
        route.get("/web/livetv", async || Redirect::to("/web/livetv/programs"));
        route.get("/web/livetv/{tab}", crate::http::handlers::web::live_tv);
        route.get("/web/preferences", crate::http::handlers::web::preferences_menu);
        route.get("/web/preferences/{section}", crate::http::handlers::web::preferences);
        route.get("/web/admin", crate::http::handlers::admin::dashboard);
        route.get("/web/admin/users/{id}", crate::http::handlers::admin::user);
        route.get("/web/admin/extensions/{id}", crate::http::handlers::admin::extension);
        route.get("/web/admin/{section}", crate::http::handlers::admin::section);
    });
    });

    route
        .fallback(async |request: Request| {
            // Outside /web, an unknown route is Jellyfin's 404 with an empty body, not an HTML page.
            if request.path().starts_with("/web") {
                return Err(laravel::abort(404));
            }
            Ok(StatusCode::NOT_FOUND)
        })
        .without_middleware::<PreventRequestForgery>();
}
