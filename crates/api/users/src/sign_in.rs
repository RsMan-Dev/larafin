//! Signing in and out: the login screen's list of users, the sign-in that issues a device token, and the logout that ends it.

use laravel::http::NoContent;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_accounts::{SignIn, UserResource, UserView, refused, session_ended, sign_in, verify};
use larafin_db::{Device, User, policy};
use larafin_preferences::Preferences;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Credentials {
    username: String,
    pw: Option<String>,
}

/// `POST /Users/AuthenticateByName`: issues a device token. Imported Jellyfin hashes are
/// checked once, then replaced by a Laravel hash.
pub async fn authenticate_by_name(input: ValidRequest<Credentials>) -> laravel::Result<Scoped<UserView, SignIn>> {
    let (credentials, request) = input.into_parts();
    let pw = credentials.pw.unwrap_or_default();
    // an `auth` extension (a directory server) decides first, and may create the account
    let decided = larafin_extensions::check_password(&credentials.username, &pw).await;
    let Some(mut user) = User::named(&credentials.username).await? else {
        return refused(&credentials.username, &request).await;
    };
    let verified = match decided {
        Some(ok) => ok,
        None => verify(&mut user, &pw).await?,
    };
    if !verified {
        return refused(&user.name, &request).await;
    }
    if decided.is_none() && !pw.is_empty() && laravel::hash::needs_rehash(&user.password) {
        update!(user { password: &pw, last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    } else {
        update!(user { last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    }
    larafin_accounts::forget().await?;
    sign_in(&user, &request).await
}

/// `GET /Users/Public`: the login screen's users, as Jellyfin: all of them while the wizard runs, then neither hidden nor
/// disabled, allowed on the caller's device, and allowed remote access when the caller is not local.
pub async fn public(request: Request) -> laravel::Result<Scoped<UserView, Vec<UserResource>>> {
    let legacy = laravel::resolve::<Preferences>().await?.legacy_authorization().await?;
    let device = larafin_accounts::auth_header(&request, legacy).and_then(|h| larafin_accounts::field(h, "deviceid")).filter(|d| !d.trim().is_empty());
    let local = larafin_accounts::local(request.ip()).await?;
    let wizard = larafin_accounts::pending().await?;
    let users: Vec<User> = User::query().order_by(User::name).get().await?.into_iter().filter(|u| {
        let p = policy(u);
        wizard || (!u.is_disabled && !p.is_hidden && (local || p.enable_remote_access) && device.as_ref().is_none_or(|d| p.enable_all_devices || p.enabled_devices.contains(d)))
    }).collect();
    Ok(Scoped(UserView { server_id: server_id().to_owned() }, users.into_iter().map(UserResource).collect()))
}

/// `POST /Sessions/Logout`: forgets the device token of this request.
pub async fn logout(request: Request) -> laravel::Result<NoContent> {
    let device = larafin_accounts::device(&request).await?;
    Device::query().filter(Device::id.eq(device.id)).delete().await?;
    larafin_accounts::forget().await?;
    session_ended(&device, Some(&request.ip().to_string())).await?;
    Ok(NoContent)
}
