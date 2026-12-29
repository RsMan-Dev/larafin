//! What a DLNA request carries and its answer returns: the account that asks, the address it was sent to, and the XML and headers a device reads.

use http::{HeaderMap, HeaderValue};
use laravel::prelude::*;

use larafin_db::User;
use larafin_settings::Dlna;

/// The account shown, for a request that comes straight from the local network.
pub(crate) async fn viewer(request: &Request) -> laravel::Result<User> {
    let name = laravel::config().section::<Dlna>().user.clone();
    if name.is_empty() {
        return Err(laravel::abort(404));
    }
    let proxied = ["x-forwarded-for", "forwarded", "x-real-ip"].iter().any(|h| request.headers().contains_key(*h));
    if proxied || !larafin_accounts::local(request.ip()).await? {
        return Err(laravel::abort(403));
    }
    let user = User::named(&name).await?.filter(|u| !u.is_disabled);
    user.ok_or_else(|| laravel::Error::msg(format!("DLNA_USER names no account in use: {name}")))
}

/// Where the device that asks reaches this server.
pub(crate) fn base(request: &Request) -> String {
    let host = request.headers().get("host").and_then(|h| h.to_str().ok()).unwrap_or_default();
    format!("http://{host}")
}

pub(crate) fn text_xml(body: String) -> Response {
    let mut response = (format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{body}")).into_response();
    response.headers_mut().insert("content-type", HeaderValue::from_static("text/xml; charset=\"utf-8\""));
    response.headers_mut().insert("ext", HeaderValue::from_static(""));
    response
}

/// What a device asks to hear about a stream before it plays it.
pub(crate) fn told(mut response: Response, asked: &HeaderMap, features: &str) -> Response {
    let mode = asked.get("transfermode.dlna.org").cloned().unwrap_or(HeaderValue::from_static("Streaming"));
    response.headers_mut().insert("transfermode.dlna.org", mode);
    if let Ok(features) = HeaderValue::from_str(features) {
        response.headers_mut().insert("contentfeatures.dlna.org", features);
    }
    response
}
