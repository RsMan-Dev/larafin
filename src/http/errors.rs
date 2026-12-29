//! Jellyfin's error bodies: ProblemDetails for the API, the plain text of an ASP.NET 500, an empty 405.

use std::collections::BTreeMap;

use http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use laravel::config::Config;
use laravel::errors::Errors;
use laravel::http::{Request, Response};
use laravel::validation::InvalidInput;
use serde::Serialize;

use larafin_json::Json;

#[derive(Serialize, schemars::JsonSchema)]
struct Problem {
    #[serde(rename = "type")]
    kind: &'static str,
    title: &'static str,
    status: u16,
    errors: BTreeMap<String, Vec<String>>,
    #[serde(rename = "traceId")]
    trace_id: String,
}

pub fn configure(errors: &mut Errors, _: &Config) {
    errors.respond(render);
}

/// `/web` keeps its own pages; every other error is the API's, rendered as Jellyfin renders it.
fn render(response: Response, error: &laravel::Error, request: &Request) -> Response {
    if request.path().starts_with("/web") {
        return response;
    }
    let invalid = error.downcast_ref::<InvalidInput>();
    // Jellyfin answers a failed model validation with a 400 that lists the messages by field.
    let status = if invalid.is_some() { http::StatusCode::BAD_REQUEST } else { error.status() };
    // No route matched: Jellyfin's routing answers with an empty 404, whatever the method. The framework
    // keeps the fallback as the current route of the methods it does not run it for.
    let unrouted = status == http::StatusCode::NOT_FOUND && request.current_route().is_none_or(|route| route.uri() == "/{fallback}");
    let fresh = match status.as_u16() {
        405 => Response::new(status),
        404 if unrouted => Response::new(status),
        500..=599 => Response::new((status, "Error processing request.")).with_header(CONTENT_TYPE, "text/plain; charset=utf-8"),
        _ => Response::new((status, Json(Problem {
            kind: kind(status),
            title: if invalid.is_some() { "One or more validation errors occurred." } else { status.canonical_reason().unwrap_or("Error") },
            status: status.as_u16(),
            errors: invalid.map(|i| i.errors().iter().map(|(field, messages)| (field.clone(), messages.clone())).collect()).unwrap_or_default(),
            trace_id: laravel::str::uuid().to_string(),
        }))),
    };
    // The error's own headers stay, such as `Allow` or `Retry-After`; the body's type and length are the new ones.
    let old = response.into_http();
    let mut fresh = fresh.into_http();
    for (name, value) in old.headers() {
        if name != CONTENT_TYPE && name != CONTENT_LENGTH {
            fresh.headers_mut().append(name.clone(), value.clone());
        }
    }
    Response::from_http(fresh)
}

fn kind(status: http::StatusCode) -> &'static str {
    match status.as_u16() {
        401 => "https://tools.ietf.org/html/rfc9110#section-15.5.2",
        403 => "https://tools.ietf.org/html/rfc9110#section-15.5.4",
        404 => "https://tools.ietf.org/html/rfc9110#section-15.5.5",
        405 => "https://tools.ietf.org/html/rfc9110#section-15.5.6",
        409 => "https://tools.ietf.org/html/rfc9110#section-15.5.10",
        _ if status.is_server_error() => "https://tools.ietf.org/html/rfc9110#section-15.6.1",
        _ => "https://tools.ietf.org/html/rfc9110#section-15.5.1",
    }
}
