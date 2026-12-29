//! What an extension's `routes` hook answers.

use std::sync::Arc;

use laravel::axum::body::to_bytes;
use laravel::http::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use laravel::prelude::*;

use larafin_db::User;
use larafin_extensions::{Caller, HostRequest};

/// The largest body an extension's route receives.
const BODY_LIMIT: usize = 16 << 20;

/// `ANY /extensions/{id}/api/{*path}`: the request goes to the extension as the signed-in user.
pub async fn call(Authenticated(me): Authenticated<User>, Params((id, path)): Params<(String, String)>, request: Request) -> laravel::Result<Response> {
    let extension = larafin_extensions::get(&id).filter(|e| e.enabled).ok_or_else(|| laravel::abort(404))?;
    Box::pin(forward(extension, me, format!("/{path}"), request)).await
}

/// Before routing, as `built_assets`: a path under an active extension's mount (`/user_usage_stats/...`) is the same
/// call as `/extensions/{id}/api`, the signed-in user and the path as sent; any other path goes on to the router.
/// Built out of line and boxed: the caller's frame, held by every request, keeps only a pointer (a debug build overflowed).
#[inline(never)]
pub fn mounted(request: laravel::axum::extract::Request) -> std::pin::Pin<Box<dyn Future<Output = laravel::axum::response::Response> + Send>> {
    Box::pin(async move { mount(laravel::http::Request::from_http(request)).await.unwrap_or_else(|error| error.into_response()).into_http() })
}

async fn mount(request: Request) -> laravel::Result<Response> {
    let extension = larafin_extensions::mount_of(request.path()).ok_or_else(|| laravel::abort(404))?;
    let me = larafin_accounts::user_of(&request).await?.ok_or_else(|| laravel::abort(401))?;
    let path = request.path().trim_start_matches('/').to_owned();
    // Boxed: the state of a call stays out of the stack that every request's future holds.
    Box::pin(forward(extension, me, path, request)).await
}

async fn forward(extension: Arc<larafin_extensions::Extension>, me: User, path: String, request: Request) -> laravel::Result<Response> {
    let token = larafin_accounts::token(&request, true);
    let ip = Some(request.ip());
    let method = request.method().to_string();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let headers = request.headers().iter().filter(|(n, _)| *n != "authorization" && *n != "cookie").filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_owned()))).collect();
    // shortcut: a multipart body reaches the extension empty, the framework keeps only its fields; read raw bytes if an extension needs uploads.
    let body = to_bytes(request.into_http().into_body(), BODY_LIMIT).await.map_err(|_| laravel::abort(413))?.to_vec();
    let user = Some(me.id.simple().to_string());
    let sent = HostRequest { method, path, query, headers, body, user };
    let answer = larafin_extensions::handle(extension, Caller { user: Some(me.id), token, ip, me: Some((me.id, me.name.clone(), me.is_admin)), ..Caller::default() }, sent).await;
    Ok(answered(answer))
}

/// An extension's answer as the HTTP response: a whole body, or a streamed one as its chunks come.
pub(crate) fn answered(answer: larafin_extensions::Answer) -> Response {
    let (status, headers, mut response) = match answer {
        larafin_extensions::Answer::Whole(answer) => (answer.status, answer.headers, answer.body.into_response()),
        larafin_extensions::Answer::Streamed { status, headers, mut chunks } => {
            let body = laravel::stream::stream! {
                while let Some(chunk) = chunks.recv().await {
                    yield chunk;
                }
            };
            (status, headers, laravel::axum::body::Body::from_stream(body).into_response())
        }
    };
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            // The body's default type is replaced, not joined; other headers such as Set-Cookie may repeat.
            if name == CONTENT_TYPE {
                response.headers_mut().insert(name, value);
            } else {
                response.headers_mut().append(name, value);
            }
        }
    }
    response
}
