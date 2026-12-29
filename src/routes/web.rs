use laravel::auth::Authenticate;
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;

use crate::http::handlers::{admin, extensions, web};

pub fn routes(route: &mut Router) {
    route.get("/", async || Redirect::to("/web"));
    // The Jellyfin webOS and Tizen apps open the web client at /web/index.html.
    route.get("/web/index.html", async || Redirect::to("/web"));
    route.get("/web/wizard/{step}", web::wizard);
    route.middleware(web::to_wizard).group(|route| {
    route.get("/web/login", web::show_login);
    route.post("/web/login", web::login).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.post("/web/login/quick", web::quick_login).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.get("/web/login/{id}/{*path}", extensions::login).middleware(Throttle::per_minute(30).bucket("sign-in"));
    route.get("/web/forgotpasswordpin", web::forgot_password);
    route.middleware(Authenticate).middleware(web::still_allowed).group(|route| {
        route.post("/web/logout", web::logout);
        route.get("/web", web::home);
        route.get("/web/libraries/{id}", web::library);
        route.get("/web/items/{id}", web::item);
        route.get("/web/items/{id}/play", web::player);
        route.get("/web/items/{id}/slideshow", web::slideshow);
        route.get("/web/items/{id}/read", web::reader);
        route.get("/web/items/{id}/stream", web::stream);
        route.get("/web/items/{id}/hls/main.m3u8", web::playlist);
        route.get("/web/items/{id}/hls/{n}", web::segment);
        route.get("/web/items/{id}/live.m3u8", web::live_playlist);
        route.get("/web/items/{id}/hls/live/{n}", web::live_segment);
        route.post("/web/items/{id}/progress", web::progress);
        route.get("/web/search", web::search);
        route.get("/web/extensions/{id}/{*path}", web::extension);
        // `{*path}` needs a segment: the page's own address, `/web/extensions/{id}/`, has none.
        route.get("/web/extensions/{id}/", web::extension_home);
        route.get("/web/queue", web::queue);
        route.get("/web/lyrics", web::lyrics);
        route.get("/web/livetv", async || Redirect::to("/web/livetv/programs"));
        route.get("/web/livetv/{tab}", web::live_tv);
        route.get("/web/preferences", web::preferences_menu);
        route.get("/web/preferences/{section}", web::preferences);
        route.get("/web/admin", admin::dashboard);
        route.get("/web/admin/users/{id}", admin::user);
        route.get("/web/admin/extensions/{id}", admin::extension);
        route.get("/web/admin/{section}", admin::section);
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
