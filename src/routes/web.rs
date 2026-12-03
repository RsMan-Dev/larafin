use laravel::http::middleware::PreventRequestForgery;
use laravel::inertia;
use laravel::prelude::*;

pub fn routes(route: &mut Router) {
    route.get("/", async || inertia::render("Home", ()));

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
