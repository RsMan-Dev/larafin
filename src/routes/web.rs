use laravel::auth::Authenticate;
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{admin, web};

pub fn routes(route: &mut Router) {
    route.get("/", async || Redirect::to("/web"));
    route.get("/web/login", web::show_login);
    route.post("/web/login", web::login);
    route.middleware(Authenticate).group(|route| {
        route.post("/web/logout", web::logout);
        route.get("/web", web::home);
        route.get("/web/libraries/{id}", web::library);
        route.get("/web/items/{id}", web::item);
        route.get("/web/items/{id}/play", web::player);
        route.get("/web/items/{id}/stream", web::stream);
        route.get("/web/items/{id}/hls/main.m3u8", web::playlist);
        route.get("/web/items/{id}/hls/{n}", web::segment);
        route.post("/web/items/{id}/progress", web::progress);
        route.get("/web/search", web::search);
        route.get("/web/admin", admin::show);
        route.post("/web/admin/users", admin::store_user);
        route.post("/web/admin/users/{id}", admin::update_user);
        route.post("/web/admin/users/{id}/delete", admin::delete_user);
        route.post("/web/admin/libraries", admin::store_library);
        route.post("/web/admin/libraries/{id}/delete", admin::delete_library);
        route.post("/web/admin/libraries/{id}/scan", admin::scan_library);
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
