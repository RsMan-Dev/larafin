//! The dashboard's `BaseUrl`: every route answers under that prefix, and a path without it is redirected there, as
//! Jellyfin's `BaseUrlRedirectionMiddleware` does. Read at boot, like Jellyfin, which applies it after a restart.

use std::sync::LazyLock;

use laravel::axum::extract::OriginalUri;
use http::Request;
use http::uri::{PathAndQuery, Uri};

static PREFIX: LazyLock<String> = LazyLock::new(|| normalize(crate::jellyfin::access::saved("network")["BaseUrl"].as_str().unwrap_or("")));

/// A request that came without the prefix, to be redirected.
#[derive(Clone)]
struct Unprefixed;

/// `/prefix` without a trailing slash, or empty.
fn normalize(base: &str) -> String {
    let base = base.trim().trim_matches('/');
    if base.is_empty() { String::new() } else { format!("/{base}") }
}

/// The path below `prefix`, `/` for the prefix itself; None when the path is outside it.
fn below(prefix: &str, path: &str) -> Option<String> {
    let rest = path.strip_prefix(prefix)?;
    match rest {
        "" => Some("/".to_owned()),
        r if r.starts_with('/') => Some(r.to_owned()),
        _ => None,
    }
}

/// Takes the prefix off the path the router sees, or marks the request for redirection.
pub fn strip<B>(mut request: Request<B>) -> Request<B> {
    let prefix = PREFIX.as_str();
    if prefix.is_empty() {
        return request;
    }
    let Some(path) = below(prefix, request.uri().path()) else {
        request.extensions_mut().insert(Unprefixed);
        return request;
    };
    let pq = match request.uri().query() {
        Some(q) => format!("{path}?{q}"),
        None => path,
    };
    let mut parts = request.uri().clone().into_parts();
    if let Ok(pq) = PathAndQuery::try_from(pq) {
        parts.path_and_query = Some(pq);
        if let Ok(uri) = Uri::from_parts(parts) {
            if let Some(original) = request.extensions_mut().get_mut::<OriginalUri>() {
                original.0 = uri.clone();
            }
            *request.uri_mut() = uri;
        }
    }
    request
}

/// Sends a path without the prefix under it. Jellyfin sends it to its default page; keeping the path also lets this
/// server's own pages, whose links carry no prefix, work behind it. A 307 keeps the method and body of a form.
#[laravel::http::middleware]
pub async fn redirect(request: laravel::http::Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
    // An extension's call: its own route already went through this.
    if request.extension::<crate::extensions::InProcess>().is_some() {
        return Ok(next.run(request).await);
    }
    if request.extension::<Unprefixed>().is_none() {
        return Ok(next.run(request).await);
    }
    let target = format!("{}{}", PREFIX.as_str(), request.uri().path_and_query().map_or("/", |pq| pq.as_str()));
    let status = if matches!(request.method().as_str(), "GET" | "HEAD") { 302 } else { 307 };
    Ok(laravel::http::Response::new(laravel::http::Redirect::to(target).status(status)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_is_normalized_and_stripped() {
        assert_eq!(normalize(" /jf/ "), "/jf");
        assert_eq!(normalize("/"), "");
        assert_eq!(below("/jf", "/jf/Users/Me").as_deref(), Some("/Users/Me"));
        assert_eq!(below("/jf", "/jf").as_deref(), Some("/"));
        assert_eq!(below("/jf", "/jfx/web"), None);
        assert_eq!(below("/jf", "/web"), None);
    }
}
