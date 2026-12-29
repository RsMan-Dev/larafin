//! The requests an extension makes: out to the network, or to the server's own API, in process when the router is there.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use laravel::http::client;

use crate::bindings::larafin::extension::types::{Request, Response};
use crate::host::middleware::{ROUTER, in_process_marks};
use crate::host::state::State;

impl State {
    pub(crate) async fn fetch(&mut self, request: Request) -> Result<Response, String> {
        self.allow("http")?;
        let url = if request.query.is_empty() { request.path.clone() } else { format!("{}?{}", request.path, request.query) };
        send(url, request, self.timeout()).await
    }

    pub(crate) async fn api(&mut self, request: Request) -> Result<Response, String> {
        self.allow("api")?;
        let token = self.api_token().await?;
        let mut request = request;
        request.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        request.headers.push(("Authorization".into(), format!("MediaBrowser Token=\"{token}\"")));
        let wants = wants_msgpack(&request);
        let timeout = self.timeout();
        let router = ROUTER.read().unwrap().clone();
        let answer = match router {
            Some(router) => in_process(router, request, timeout, self.caller.ip).await,
            None => {
                let config = laravel::config();
                let server = config.section::<laravel::config::server::Server>();
                let host = if server.host == "0.0.0.0" || server.host == "::" { "127.0.0.1" } else { server.host.as_str() };
                let path = request.path.trim_start_matches('/');
                let url = format!("http://{host}:{}/{path}{}{}", server.port, if request.query.is_empty() { "" } else { "?" }, request.query);
                send(url, request, timeout).await
            }
        };
        answer.map(|answer| if wants { to_msgpack(answer) } else { answer })
    }
}

/// Whether the extension asked for MessagePack.
pub(crate) fn wants_msgpack(request: &Request) -> bool {
    request.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("accept") && v == "application/msgpack")
}

/// Headers an extension may not pass on: they would tell the router another client address than the one that connected.
pub(crate) fn forwarded(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "forwarded" | "x-real-ip" | "accept-encoding" | "host") || name.starts_with("x-forwarded-")
}

pub(crate) async fn in_process(router: axum::Router, request: Request, timeout: Duration, ip: Option<IpAddr>) -> Result<Response, String> {
    let method = http::Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let uri = format!("/{}{}{}", request.path.trim_start_matches('/'), if request.query.is_empty() { "" } else { "?" }, request.query);
    let mut builder = http::Request::builder().method(method).uri(uri);
    for (name, value) in request.headers.iter().filter(|(n, _)| !forwarded(n)) {
        builder = builder.header(name, value);
    }
    let mut sent = builder.body(axum::body::Body::from(request.body)).map_err(|e| e.to_string())?;
    sent.extensions_mut().insert(axum::extract::ConnectInfo(SocketAddr::new(ip.unwrap_or(Ipv4Addr::LOCALHOST.into()), 0)));
    in_process_marks(&mut sent);
    let call = tower::ServiceExt::oneshot(router, sent);
    let answer = tokio::time::timeout(timeout, call).await.map_err(|_| "the request timed out".to_owned())?.unwrap_or_else(|never| match never {});
    let status = answer.status().as_u16();
    let headers = answer.headers().iter().filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned()))).collect();
    let body = axum::body::to_bytes(answer.into_body(), 64 << 20).await.map_err(|e| e.to_string())?.to_vec();
    Ok(Response { status, headers, body })
}

/// The JSON answer as MessagePack, for an extension that asked for it; it stays JSON when it does not transcode.
pub(crate) fn to_msgpack(mut answer: Response) -> Response {
    if !answer.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("content-type") && v.starts_with("application/json")) {
        return answer;
    }
    let mut out = Vec::new();
    let transcoded = serde_transcode::transcode(&mut serde_json::Deserializer::from_slice(&answer.body), &mut rmp_serde::Serializer::new(&mut out).with_struct_map().with_human_readable());
    if transcoded.is_err() {
        return answer;
    }
    answer.body = out;
    answer.headers.retain(|(n, _)| !n.eq_ignore_ascii_case("content-length"));
    for (n, v) in &mut answer.headers {
        if n.eq_ignore_ascii_case("content-type") {
            *v = "application/msgpack".into();
        }
    }
    answer
}

pub(crate) async fn send(url: String, request: Request, timeout: Duration) -> Result<Response, String> {
    let method = http::Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let content_type = request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("content-type")).map_or("application/octet-stream".to_owned(), |(_, v)| v.clone());
    // errors name only the origin: a webhook's path or query may hold its token
    let origin = url.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let mut pending = client::request(method, url).timeout(timeout);
    for (name, value) in request.headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("content-type")) {
        pending = pending.header(name, value);
    }
    if !request.body.is_empty() {
        pending = pending.body(request.body, content_type);
    }
    let answer = pending.send().await.map_err(|e| {
        match std::error::Error::source(&e) {
            _ if e.is_timeout() => format!("the request to {origin} timed out"),
            Some(reason) => format!("the request to {origin} failed: {reason}"),
            None => format!("the request to {origin} failed"),
        }
    })?;
    let headers = answer.headers().iter().filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned()))).collect();
    Ok(Response { status: answer.status().as_u16(), headers, body: answer.bytes().to_vec() })
}
