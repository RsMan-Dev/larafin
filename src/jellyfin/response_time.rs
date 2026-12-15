//! Jellyfin's `ResponseTimeMiddleware`: every response carries `X-Response-Time-ms`, and one slower than the
//! dashboard's `SlowResponseThresholdMs` is logged when `EnableSlowResponseWarning` is on.

use laravel::http::{Next, Request, Response};

/// The warning's switch and threshold, with Jellyfin's defaults when the dashboard never saved them.
fn slow_after() -> Option<u128> {
    let system = crate::jellyfin::access::saved("system");
    let enabled = system["EnableSlowResponseWarning"].as_bool().unwrap_or(true);
    enabled.then(|| system["SlowResponseThresholdMs"].as_u64().unwrap_or(500) as u128)
}

#[laravel::http::middleware]
pub async fn response_time(request: Request, next: Next) -> Response {
    // An extension's call: its own route already went through this.
    if request.extension::<crate::extensions::InProcess>().is_some() {
        return next.run(request).await;
    }
    let started = std::time::Instant::now();
    let (method, uri, ip) = (request.method().clone(), request.uri().clone(), request.ip());
    let mut response = next.run(request).await;
    let elapsed = started.elapsed().as_millis();
    response.headers_mut().insert("x-response-time-ms", http::HeaderValue::from(elapsed as u64));
    // Nothing is slower than a limit when it took under a millisecond: the settings are read only past it.
    if elapsed > 0 && slow_after().is_some_and(|limit| elapsed > limit) {
        tracing::warn!(%method, path = uri.path(), %ip, elapsed_ms = elapsed as u64, status = response.status().as_u16(), "slow HTTP response");
    }
    response
}
