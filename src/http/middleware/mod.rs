pub mod api_token;
mod built_assets;
mod framed;
mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use crate::prelude::*;

pub use built_assets::built_assets;
pub use framed::{framed_cookies, framed_token};
pub use handle_inertia_requests::HandleInertiaRequests;

/// The framework's security headers but `X-Frame-Options`: the webOS app shows our pages inside its own frame.
#[middleware]
pub async fn security_headers(request: Request, next: Next) -> Response {
    // An extension's call: its own route already went through this.
    if request.extension::<crate::extensions::InProcess>().is_some() {
        return next.run(request).await;
    }
    let mut response = next.run(request).await;
    response.headers_mut().entry(http::header::X_CONTENT_TYPE_OPTIONS).or_insert(http::HeaderValue::from_static("nosniff"));
    response
}

/// A request's search writes commit once, after its response, instead of once per row.
#[middleware]
pub async fn search_commits(request: Request, next: Next) -> Response {
    // Dropped at the end or when the client hangs up mid-request: the commit runs either way.
    struct Commit;
    impl Drop for Commit {
        fn drop(&mut self) {
            tokio::spawn(crate::search::embedded::commit_all());
        }
    }
    let _commit = Commit;
    crate::search::embedded::deferring(next.run(request)).await
}
