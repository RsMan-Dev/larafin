pub mod api_token;
mod framed;
mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use framed::{framed_cookies, framed_token};
pub use handle_inertia_requests::HandleInertiaRequests;

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
