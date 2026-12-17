//! Vite's hashed files, served precompressed and cached for good: a new build is a new URL.
//! Remove when laravel-rust's static files serve `.br`/`.gz` and mark built assets immutable.

use std::sync::LazyLock;

use laravel::axum::extract::Request;
use laravel::axum::middleware::Next;
use laravel::axum::response::{IntoResponse, Response};
use tower::ServiceExt;
use tower_http::services::ServeDir;

const PREFIX: &str = "/build/assets/";

static FILES: LazyLock<ServeDir> =
    LazyLock::new(|| ServeDir::new(laravel::config().app.public_path("")).precompressed_br().precompressed_gzip());

pub async fn built_assets(request: Request, next: Next) -> Response {
    let read = matches!(*request.method(), http::Method::GET | http::Method::HEAD);
    if !read || !request.uri().path().starts_with(PREFIX) {
        // Checked here, not in an async fn: a request outside every mount adds no frame to the stack.
        if crate::extensions::mount_of(request.uri().path()).is_some() {
            return crate::http::handlers::extensions::mounted(request).await;
        }
        return next.run(request).await;
    }
    let Ok(mut response) = FILES.clone().oneshot(request).await;
    if response.status().is_success() {
        response.headers_mut().insert(http::header::CACHE_CONTROL, http::HeaderValue::from_static("public, max-age=31536000, immutable"));
    }
    response.into_response()
}
