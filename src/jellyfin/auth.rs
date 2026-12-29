//! Jellyfin clients send their token in several places; the stored token is a SHA-256 hash.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;
use laravel::event::{Event, listener};
use sha2::{Digest, Sha256};

use crate::jellyfin::api::dashboard;
use crate::models::{AccountChanging, Device, User};

/// When each token's device last had its date written, in seconds.
static TOUCHED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, i64>>> = std::sync::LazyLock::new(Default::default);

/// Each token's user and device, read once per [`TTL`]. Cleared by [`forget`] after every write to `users` or `devices`.
type Cached = std::collections::HashMap<String, (User, Device, Instant)>;
static CACHE: std::sync::LazyLock<std::sync::RwLock<Cached>> = std::sync::LazyLock::new(Default::default);
/// Bumped by [`forget`]: a lookup that read before a write is not stored after it.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Model hooks call [`forget`] before their write lands: nothing is stored until this instant has passed.
static QUIET_UNTIL: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
const QUIET: Duration = Duration::from_secs(2);
const TTL: Duration = Duration::from_secs(30);
/// Dropped, not evicted, past this many tokens.
const MAX_ENTRIES: usize = 4096;

#[singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        user_of(request).await
    }
}

/// The user of a request's token, which only reads the request.
pub async fn user_of(request: &Request) -> laravel::Result<Option<User>> {
    let Some(token) = token(request, dashboard::legacy_authorization().await?) else { return Ok(None) };
    let hash = hash(&token);
    let Some((user, _)) = resolve(hash.clone()).await? else { return Ok(None) };
    let now = laravel::now().timestamp();
    // The dashboard's sessions list reads the device's date; once a minute per token (and after a boot) is precise enough, and costs no read.
    let stale = {
        let mut touched = TOUCHED.lock().unwrap();
        let fresh = touched.get(&hash).is_some_and(|t| now.as_second() - t <= 60);
        if !fresh {
            touched.insert(hash.clone(), now.as_second());
        }
        !fresh
    };
    if stale {
        // Off the request: the commit waits for a disk flush (3 to 17 ms), and a lost timestamp is harmless.
        // SessionManager.LogSessionActivity: the user's own date moves with the device's, so at most once a minute per token.
        let mut account = user.clone();
        laravel::task::background(async move {
            Device::query().filter(Device::access_token.eq(hash)).update().last_activity_at(Some(now)).await?;
            laravel::model::update!(account { last_activity_at: Some(now) }).await?;
            Ok(())
        })?;
    }
    // Jellyfin checks the account on every request: disabled, remote access, parental schedule.
    if crate::jellyfin::access::refusal(&user, request.ip()).await?.is_some() {
        return Ok(None);
    }
    Ok(Some(user))
}

/// The device row (the session) the request's token belongs to.
pub async fn device(request: &Request) -> laravel::Result<Device> {
    let token = token(request, dashboard::legacy_authorization().await?).or_abort(401)?;
    device_of(hash(&token)).await?.or_abort(401)
}

/// The session the request reports to: Jellyfin keys it by the header's `Client` and `DeviceId` with the
/// user, so a token sent under another device id reports to that device's session.
// shortcut: with no signed-in row for that device id the token's own row stands in, where Jellyfin opens a new session.
pub async fn session(request: &Request) -> laravel::Result<Device> {
    let device = device(request).await?;
    let header = auth_header(request, dashboard::legacy_authorization().await?);
    let (Some(id), Some(client)) = (header.and_then(|h| field(h, "DeviceId")), header.and_then(|h| field(h, "Client"))) else { return Ok(device) };
    if id == device.device_id && client == device.app_name {
        return Ok(device);
    }
    let same = Device::query().filter(Device::user_id.eq(device.user_id) & Device::device_id.eq(id) & Device::app_name.eq(client) & Device::api_key.is_null()).first().await?;
    Ok(same.unwrap_or(device))
}

/// Read once per request: the guard and the handlers that need the session both ask for it.
#[laravel::once]
async fn device_of(hash: String) -> laravel::Result<Option<Device>> {
    if let Some((_, device)) = cached(&hash) {
        return Ok(Some(device));
    }
    Device::first_where(Device::access_token.eq(hash)).await
}

/// The user and device a token belongs to, from the cache or else read and kept. A token with no device,
/// or whose user is gone, resolves to nothing, and nothing is kept.
async fn resolve(hash: String) -> laravel::Result<Option<(User, Device)>> {
    if let Some(hit) = cached(&hash) {
        return Ok(Some(hit));
    }
    let generation = GENERATION.load(Ordering::SeqCst);
    let Some(device) = Device::first_where(Device::access_token.eq(hash.clone())).await? else { return Ok(None) };
    let Some(user) = User::find(device.user_id).await? else { return Ok(None) };
    let quiet = QUIET_UNTIL.lock().unwrap().is_some_and(|until| Instant::now() < until);
    let mut cache = CACHE.write().unwrap();
    if !quiet && GENERATION.load(Ordering::SeqCst) == generation {
        if cache.len() >= MAX_ENTRIES {
            cache.clear();
        }
        cache.insert(hash, (user.clone(), device.clone(), Instant::now()));
    }
    Ok(Some((user, device)))
}

fn cached(hash: &str) -> Option<(User, Device)> {
    let cache = CACHE.read().unwrap();
    let (user, device, at) = cache.get(hash)?;
    (at.elapsed() <= TTL).then(|| (user.clone(), device.clone()))
}

/// Drops every cached token. Call it after a write to `users` or `devices` has committed, so that a read
/// made before the write cannot be kept after it.
pub fn forget() {
    *QUIET_UNTIL.lock().unwrap() = Some(Instant::now() + QUIET);
    GENERATION.fetch_add(1, Ordering::SeqCst);
    CACHE.write().unwrap().clear();
}

/// For model hooks, which run before the write: forget now, and again once the surrounding transaction commits.
pub async fn forget_around_write() -> laravel::Result<()> {
    forget();
    laravel::db::after_commit(|| async {
        forget();
        Ok(())
    })
    .await
}

/// The models' hooks dispatch `AccountChanging` before their write: the listener runs inside that dispatch, so
/// the cache is dropped before the write, and its error stops the write.
#[listener(at_dispatch)]
pub async fn forget_tokens_around_write(_: Event<AccountChanging>) -> laravel::Result<()> {
    forget_around_write().await
}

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
pub fn url_decode(value: &str) -> String {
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
