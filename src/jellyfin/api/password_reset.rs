//! Forgotten passwords, as Jellyfin handles them: from the local network only, a PIN is written to a
//! file on the server; whoever reads it can enter it, and the password becomes that PIN.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};

use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::models::User;

const LIFETIME_SECONDS: i64 = 1800;

/// PIN to (user, expiry, file).
static PINS: LazyLock<Mutex<HashMap<String, (Uuid, i64, String)>>> = LazyLock::new(Default::default);

fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.to_ipv4_mapped().is_some_and(|v4| local(v4.into())),
    }
}

fn iso(seconds: i64) -> String {
    laravel::time::Timestamp::from_second(seconds).map(|t| t.to_string()).unwrap_or_default()
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct Forgot {
    entered_username: String,
}

/// `POST /users/forgot_password`
pub async fn start(request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    if !local(request.ip()) {
        return Ok(Json(Pascal(json!({ "action": "InNetworkRequired", "pin_file": null, "pin_expiration_date": null }))));
    }
    let input: Forgot = request.parse()?;
    let Some(user) = User::first_where(User::name.eq(&input.entered_username)).await?.filter(|u| !u.is_disabled) else {
        return Ok(Json(Pascal(json!({ "action": "ContactAdmin", "pin_file": null, "pin_expiration_date": null }))));
    };
    let pin = laravel::str::uuid().simple().to_string()[..8].to_owned();
    let expires = laravel::now().timestamp().as_second() + LIFETIME_SECONDS;
    let file = format!("jellyfin/password_reset/{}.json", laravel::str::uuid().simple());
    let content = json!({ "Pin": pin, "UserName": user.name, "ExpirationDate": iso(expires) });
    storage::disk("local")?.put(&file, content.to_string().into_bytes()).await?;
    PINS.lock().unwrap().insert(pin, (user.id, expires, file.clone()));
    Ok(Json(Pascal(json!({ "action": "PinCode", "pin_file": format!("{file} (local disk)"), "pin_expiration_date": iso(expires) }))))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct Pin {
    pin: String,
}

/// `POST /users/forgot_password/pin`
pub async fn redeem(request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    let input: Pin = request.parse()?;
    let found = PINS.lock().unwrap().remove(input.pin.trim());
    let Some((user, _, file)) = found.filter(|(_, expires, _)| *expires > laravel::now().timestamp().as_second()) else {
        return Ok(Json(Pascal(json!({ "success": false, "users_reset": [] }))));
    };
    storage::disk("local")?.delete(&file).await?;
    let mut user = User::find(user).await?.or_abort(404)?;
    update!(user { password: input.pin.trim() }).await?;
    Ok(Json(Pascal(json!({ "success": true, "users_reset": [user.name] }))))
}
