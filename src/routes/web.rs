use laravel::auth::Authenticate;
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::web;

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
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
