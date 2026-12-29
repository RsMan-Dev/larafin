//! Signing in: the password check and its lockout, the device token a sign-in issues, and the lines the activity log writes for it.

use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::{Activity, Device, User};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::boot::BOOTED;
use crate::header::{auth_header, field, hash};
use crate::token_cache::forget;
use crate::user_resource::{UserResource, UserView};

/// Checks `password` as Jellyfin does: a wrong one counts towards the lockout, a right one clears the count.
pub async fn verify(user: &mut User, password: &str) -> laravel::Result<bool> {
    crate::password::upgrade_imported(user, password).await?;
    // Jellyfin: a user with no password (stored empty) signs in with an empty one, and only with it.
    let accepted = if user.password.as_str().is_empty() { password.is_empty() } else { laravel::hash::check(password, &user.password).await };
    if !accepted {
        failed_attempt(user).await?;
        return Ok(false);
    }
    let mut policy = user.policy.clone().unwrap_or_default();
    if policy.invalid_login_attempt_count != 0 && !user.is_disabled {
        policy.invalid_login_attempt_count = 0;
        update!(user { policy: Some(policy) }).await?;
        forget().await?;
    }
    if user.jellyfin_password.is_none() && !password.is_empty() {
        crate::password::keep(user, password).await?;
    }
    Ok(true)
}

/// Jellyfin's `IncrementInvalidLoginAttemptCount`: a wrong password counts, and the limit disables the account.
async fn failed_attempt(user: &mut User) -> laravel::Result<()> {
    if user.is_disabled {
        return Ok(());
    }
    let mut policy = user.policy.clone().unwrap_or_default();
    policy.invalid_login_attempt_count += 1;
    let locked = lockout_limit(policy.login_attempts_before_lockout).is_some_and(|limit| policy.invalid_login_attempt_count >= limit);
    update!(user { policy: Some(policy), is_disabled: locked }).await?;
    forget().await?;
    if locked {
        let name = larafin_server_text::server("UserLockedOutWithName", &[&user.name]).await?;
        Activity::log("UserLockedOut", name, None, Some(user.id), None).await?;
        tracing::warn!(user = %user.name, "account disabled after too many failed sign-ins");
    }
    Ok(())
}

/// Jellyfin's stored lockout: -1 is none, 0 the default of three attempts.
fn lockout_limit(stored: i64) -> Option<i64> {
    match stored {
        ..0 => None,
        0 => Some(3),
        n => Some(n),
    }
}

/// Logs a refused sign-in with the address it came from, then refuses it; Jellyfin ties it to no user.
pub async fn refused<T>(name: &str, request: &Request) -> laravel::Result<T> {
    let name_line = larafin_server_text::server("FailedLoginAttemptWithUserName", &[name]).await?;
    Activity::log("AuthenticationFailed", name_line, Some(address(request).await?), None, None).await?;
    Err(laravel::abort(401))
}

/// Issues a device token to `user` for the client named in the request's headers.
pub async fn sign_in(user: &User, request: &Request) -> laravel::Result<Scoped<UserView, SignIn>> {
    let header = auth_header(request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).unwrap_or_default();
    let field = |name| field(header, name).unwrap_or_default();
    // Jellyfin 12 refuses a sign-in whose client fields are missing, as a legacy-only header leaves them.
    if [field("Client"), field("DeviceId"), field("Device"), field("Version")].iter().any(String::is_empty) {
        return Err(laravel::abort(400));
    }
    if crate::access::refusal(user, request.ip()).await?.is_some() {
        return refused(&user.name, request).await;
    }
    let policy = user.policy.clone().unwrap_or_default();
    // Jellyfin's `CanAccessDevice`: "User is not allowed access from this device."
    if !policy.enable_all_devices && !policy.enabled_devices.iter().any(|d| *d == field("DeviceId")) {
        return Err(laravel::abort(403));
    }
    if policy.max_active_sessions >= 1 {
        let booted = laravel::time::Timestamp::from_second(*BOOTED)?;
        let others = Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null() & Device::device_id.ne(field("DeviceId")) & Device::last_activity_at.ge(booted)).count().await?;
        if others >= policy.max_active_sessions as u64 {
            return Err(laravel::abort(403));
        }
    }
    let (device, token) = issue_token(user, &field("DeviceId"), &field("Device"), &field("Client"), &field("Version")).await?;
    log_sign_in(user, &field("Device"), &request.ip().to_string()).await?;
    let name = larafin_server_text::server("AuthenticationSucceededWithUserName", &[&user.name]).await?;
    Activity::log("AuthenticationSucceeded", name, Some(address(request).await?), Some(user.id), None).await?;
    crate::SignedIn { user: user.id, client: field("Client") }.dispatch().await?;

    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, SignIn {
        user: UserResource(user.clone()),
        session_info: SessionInfo {
            id: device.id.to_string(),
            user_id: user.id.simple().to_string(),
            user_name: user.name.clone(),
            device_id: field("DeviceId"),
            device_name: field("Device"),
            client: field("Client"),
            application_version: field("Version"),
            last_activity_date: device.last_activity_at.map(|t| t.to_string()),
            last_playback_check_in: larafin_ids::NEVER,
            playable_media_types: Vec::new(),
            is_active: true,
            supports_media_control: false,
            supports_remote_control: false,
            has_custom_device_name: false,
            supported_commands: Vec::new(),
            server_id: server_id().to_owned(),
        },
        access_token: token,
        server_id: server_id().to_owned(),
    }))
}

/// A new session for `user` on one device, replacing the device's previous one; the token is only known here.
pub async fn issue_token(user: &User, device_id: &str, device_name: &str, client: &str, version: &str) -> laravel::Result<(Device, String)> {
    let token = laravel::str::random(32);
    // A session started before the start time was fixed would be hidden from the sessions list.
    std::sync::LazyLock::force(&BOOTED);
    Device::query().filter(Device::user_id.eq(user.id) & Device::device_id.eq(device_id)).delete().await?;
    forget().await?;
    let device = create!(Device {
        user_id: user.id,
        access_token: hash(&token),
        device_id: device_id.to_owned(),
        device_name: device_name.to_owned(),
        app_name: client.to_owned(),
        app_version: version.to_owned(),
        last_activity_at: laravel::now(),
    })
    .await?;
    Ok((device, token))
}

/// Jellyfin's sign-in line; an extension's own session is no sign-in, as a plugin's API key is none.
pub(crate) async fn log_sign_in(user: &User, device_name: &str, ip: &str) -> laravel::Result<()> {
    let name = larafin_server_text::server("UserOnlineFromDevice", &[&user.name, device_name]).await?;
    Activity::log("SessionStarted", name, Some(larafin_server_text::server("LabelIpAddressValue", &[ip]).await?), Some(user.id), None).await
}

/// The body of a successful sign-in: the user, the new session and its token.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct SignIn {
    user: UserResource,
    session_info: SessionInfo,
    access_token: String,
    server_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct SessionInfo {
    id: String,
    user_id: String,
    user_name: String,
    device_id: String,
    device_name: String,
    client: String,
    application_version: String,
    last_activity_date: Option<String>,
    last_playback_check_in: &'static str,
    playable_media_types: Vec<String>,
    is_active: bool,
    supports_media_control: bool,
    supports_remote_control: bool,
    has_custom_device_name: bool,
    supported_commands: Vec<String>,
    server_id: String,
}

/// Jellyfin's "{user} has disconnected from {device}" line, with the address it came from.
pub async fn session_ended(device: &Device, ip: Option<&str>) -> laravel::Result<()> {
    let user = User::find(device.user_id).await?.map(|u| u.name).unwrap_or_default();
    let name = larafin_server_text::server("UserOfflineFromDevice", &[&user, &device.device_name]).await?;
    let address = match ip {
        Some(ip) => Some(larafin_server_text::server("LabelIpAddressValue", &[ip]).await?),
        None => None,
    };
    Activity::log("SessionEnded", name, address, Some(device.user_id), None).await
}

async fn address(request: &Request) -> laravel::Result<String> {
    larafin_server_text::server("LabelIpAddressValue", &[&request.ip().to_string()]).await
}
