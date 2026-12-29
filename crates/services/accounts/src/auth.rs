//! The request guard that reads a request's user from its token, and the device (the session) the request reports to.

use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use larafin_db::{Device, User};

use crate::header::{auth_header, field, hash, token};
use crate::token_cache::{TokenCache, resolve};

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
    let Some(token) = token(request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?) else { return Ok(None) };
    let hash = hash(&token);
    let Some((user, _)) = resolve(hash.clone()).await? else { return Ok(None) };
    let now = laravel::now().timestamp();
    let tokens = laravel::resolve::<TokenCache>().await?;
    // The dashboard's sessions list reads the device's date; once a minute per token (and after a boot) is precise enough, and costs no read.
    let stale = {
        let mut touched = tokens.touched.lock().unwrap();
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
    if crate::access::refusal(&user, request.ip()).await?.is_some() {
        return Ok(None);
    }
    Ok(Some(user))
}

/// The device row (the session) the request's token belongs to.
pub async fn device(request: &Request) -> laravel::Result<Device> {
    let token = token(request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).or_abort(401)?;
    device_of(hash(&token)).await?.or_abort(401)
}

/// The session the request reports to: Jellyfin keys it by the header's `Client` and `DeviceId` with the
/// user, so a token sent under another device id reports to that device's session.
// shortcut: with no signed-in row for that device id the token's own row stands in, where Jellyfin opens a new session.
pub async fn session(request: &Request) -> laravel::Result<Device> {
    let device = device(request).await?;
    let header = auth_header(request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?);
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
    if let Some((_, device)) = laravel::resolve::<TokenCache>().await?.cached(&hash) {
        return Ok(Some(device));
    }
    Device::first_where(Device::access_token.eq(hash)).await
}
