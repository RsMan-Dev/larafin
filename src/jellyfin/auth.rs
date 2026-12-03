//! Jellyfin clients send their token in several places; the stored token is a SHA-256 hash.

use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::models::{Device, User};

#[singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        let Some(token) = token(request) else { return Ok(None) };
        let Some(mut device) = device_of(hash(&token)).await? else { return Ok(None) };
        let user_id = device.user_id;
        // The dashboard's sessions list reads this; once a minute is precise enough and spares a write per request.
        let now = laravel::now().timestamp();
        if device.last_activity_at.is_none_or(|t| now.as_second() - t.as_second() > 60) {
            // Off the request: the commit waits for a disk flush (3 to 17 ms), and a lost timestamp is harmless.
            laravel::task::background(async move {
                laravel::model::update!(device { last_activity_at: Some(now) }).await?;
                Ok(())
            })?;
        }
        User::first_where(User::id.eq(user_id)).await
    }
}

/// The device row (the session) the request's token belongs to.
pub async fn device(request: &Request) -> laravel::Result<Device> {
    let token = token(request).or_abort(401)?;
    device_of(hash(&token)).await?.or_abort(401)
}

/// Read once per request: the guard and the handlers that need the session both ask for it.
#[laravel::once]
async fn device_of(hash: String) -> laravel::Result<Option<Device>> {
    Device::first_where(Device::access_token.eq(hash)).await
}

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token))
}

/// Token from `Authorization`/`X-Emby-Authorization` (`MediaBrowser Token="…"`), the legacy
/// token headers, or the `api_key` query key (the case layer folds `ApiKey` into it).
pub fn token(request: &Request) -> Option<String> {
    let header = ["authorization", "x-emby-authorization"].iter().filter_map(|h| request.header(*h)).find_map(|h| field(h, "Token"));
    header
        .or_else(|| request.header("x-emby-token").or(request.header("x-mediabrowser-token")).map(str::to_owned))
        .or_else(|| request.uri().query()?.split('&').find_map(|kv| kv.strip_prefix("api_key=")).map(str::to_owned))
        .filter(|t| !t.is_empty())
}

/// Reads one field of a `MediaBrowser Client="…", Device="…", Token="…"` header.
pub fn field(header: &str, name: &str) -> Option<String> {
    let rest = header.strip_prefix("MediaBrowser ").or(header.strip_prefix("Emby "))?;
    rest.split(',').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim_matches('"').to_owned())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_mediabrowser_fields() {
        let h = r#"MediaBrowser Client="Jellyfin Web", Device="Chrome", DeviceId="abc", Version="10.11.0", Token="t0k""#;
        assert_eq!(super::field(h, "Token").as_deref(), Some("t0k"));
        assert_eq!(super::field(h, "deviceid").as_deref(), Some("abc"));
        assert_eq!(super::field("Bearer x", "Token"), None);
    }
}
