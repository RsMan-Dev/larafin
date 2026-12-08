//! Forgotten passwords, as Jellyfin handles them: from the local network only, a PIN is written to a
//! file on the server; whoever reads it can enter it, and the password becomes that PIN.

use laravel::validation::{Valid, ValidRequest};
use std::net::IpAddr;

use laravel::cache;
use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use serde::Serialize;

use crate::models::User;

const LIFETIME_SECONDS: i64 = 1800;

pub(crate) fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.to_ipv4_mapped().is_some_and(|v4| local(v4.into())),
    }
}

fn iso(seconds: i64) -> String {
    laravel::time::Timestamp::from_second(seconds).map(|t| t.to_string()).unwrap_or_default()
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ResetStart {
    action: &'static str,
    pin_file: Option<String>,
    pin_expiration_date: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ResetDone {
    success: bool,
    users_reset: Vec<String>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Forgot {
    entered_username: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct PinFile {
    pin: String,
    user_name: String,
    expiration_date: String,
}

/// `POST /users/forgot_password`
pub async fn start(input: ValidRequest<Forgot>) -> laravel::Result<Json<ResetStart>> {
    let none = |action| ResetStart { action, pin_file: None, pin_expiration_date: None };
    if !local(input.request().ip()) {
        return Ok(Json(none("InNetworkRequired")));
    }
    let Some(user) = User::first_where(User::name.eq(&input.entered_username)).await?.filter(|u| !u.is_disabled) else {
        return Ok(Json(none("ContactAdmin")));
    };
    let pin = laravel::str::uuid().simple().to_string()[..8].to_owned();
    let expires = laravel::now().timestamp().as_second() + LIFETIME_SECONDS;
    let file = format!("jellyfin/password_reset/{}.json", laravel::str::uuid().simple());
    let content = PinFile { pin: pin.clone(), user_name: user.name.clone(), expiration_date: iso(expires) };
    storage::disk("local")?.put(&file, serde_json::to_string(&content)?.into_bytes()).await?;
    cache::put(&format!("password-pin:{pin}"), (user.id, &file), 30.minutes()).await?;
    Ok(Json(ResetStart { action: "PinCode", pin_file: Some(format!("{file} (local disk)")), pin_expiration_date: Some(iso(expires)) }))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Pin {
    pin: String,
}

/// `POST /users/forgot_password/pin`
pub async fn redeem(Valid(input): Valid<Pin>) -> laravel::Result<Json<ResetDone>> {
    let found: Option<(Uuid, String)> = cache::pull(&format!("password-pin:{}", input.pin.trim())).await?;
    let Some((user, file)) = found else {
        return Ok(Json(ResetDone { success: false, users_reset: Vec::new() }));
    };
    storage::disk("local")?.delete(&file).await?;
    let mut user = User::find(user).await?.or_abort(404)?;
    update!(user { password: input.pin.trim() }).await?;
    user.keep_jellyfin_password(input.pin.trim()).await?;
    Ok(Json(ResetDone { success: true, users_reset: vec![user.name] }))
}
