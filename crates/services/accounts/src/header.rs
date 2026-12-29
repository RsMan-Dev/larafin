//! Jellyfin clients send their token in several places; the stored token is a SHA-256 hash.

use laravel::prelude::*;
use sha2::{Digest, Sha256};

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token))
}

/// Token as Jellyfin 12 reads it: `MediaBrowser Token="…"`, then the `ApiKey` query key. The
/// legacy places (`X-Emby-*` headers, `Emby` scheme, `api_key` query) count only when `legacy`.
pub fn token(request: &Request, legacy: bool) -> Option<String> {
    let header = auth_header(request, legacy).and_then(|h| field(h, "Token"));
    header
        .or_else(|| legacy.then(|| request.header("x-emby-token").or(request.header("x-mediabrowser-token")).map(str::to_owned)).flatten())
        .or_else(|| query(request, "ApiKey"))
        .or_else(|| legacy.then(|| query(request, "api_key")).flatten())
        .filter(|t| !t.is_empty())
}

/// The header carrying the client's `MediaBrowser` fields: `Authorization`, or `X-Emby-Authorization`
/// when legacy and `Authorization` is empty. The `Emby` scheme is refused unless legacy.
pub fn auth_header(request: &Request, legacy: bool) -> Option<&str> {
    let header = request.header("authorization").filter(|h| !h.is_empty()).or_else(|| legacy.then(|| request.header("x-emby-authorization")).flatten())?;
    (legacy || header.starts_with("MediaBrowser ")).then_some(header)
}

/// A query key, matched without case as ASP.NET does (`ApiKey`, `apikey`).
fn query(request: &Request, key: &str) -> Option<String> {
    request.uri().query()?.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        k.eq_ignore_ascii_case(key).then(|| v.to_owned())
    })
}

/// Reads one field of a `MediaBrowser Client="…", Device="…", Token="…"` header.
pub fn field(header: &str, name: &str) -> Option<String> {
    let rest = header.strip_prefix("MediaBrowser ").or(header.strip_prefix("Emby "))?;
    rest.split(',').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        key.eq_ignore_ascii_case(name).then(|| url_decode(value.trim_matches('"')))
    })
}

/// Jellyfin reads each field through `WebUtility.UrlDecode`: `+` is a space, `%XX` a byte.
fn url_decode(value: &str) -> String {
    percent_encoding::percent_decode_str(&value.replace('+', " ")).decode_utf8_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_mediabrowser_fields() {
        let h = r#"MediaBrowser Client="Jellyfin Web", Device="Chrome", DeviceId="abc", Version="10.11.0", Token="t0k""#;
        assert_eq!(super::field(h, "Token").as_deref(), Some("t0k"));
        assert_eq!(super::field(h, "deviceid").as_deref(), Some("abc"));
        assert_eq!(super::field("Bearer x", "Token"), None);
        let h = r#"MediaBrowser Client="Jellyfin%20for%20Android", Device="Pixel%2B7+Pro", Token="t""#;
        assert_eq!(super::field(h, "Client").as_deref(), Some("Jellyfin for Android"));
        assert_eq!(super::field(h, "Device").as_deref(), Some("Pixel+7 Pro"));
    }
}
