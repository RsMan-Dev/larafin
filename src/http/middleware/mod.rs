pub mod api_token;
mod built_assets;
mod framed;
mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use built_assets::built_assets;
pub use framed::{framed_cookies, framed_token};
pub use handle_inertia_requests::HandleInertiaRequests;

/// The framework's security headers but `X-Frame-Options`: the webOS app shows our pages inside its own frame.
#[middleware]
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().entry(http::header::X_CONTENT_TYPE_OPTIONS).or_insert(http::HeaderValue::from_static("nosniff"));
    response
}

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
