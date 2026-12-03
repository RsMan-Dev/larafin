use laravel::config::Section;
use laravel::hash;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, UserResource};
use crate::jellyfin::auth;
use crate::models::{Device, User};

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct Credentials {
    username: String,
    #[serde(default)]
    pw: String,
}

/// `POST /Users/AuthenticateByName`: issues a device token. Imported Jellyfin hashes are
/// checked once, then replaced by a Laravel hash.
pub async fn authenticate_by_name(server: Section<Server>, request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    let credentials: Credentials = request.parse()?;
    let mut user = User::first_where(User::name.eq(&credentials.username)).await?.or_abort(401)?;
    user.upgrade_imported_password(&credentials.pw).await?;
    if !hash::check(&credentials.pw, &user.password).await || user.is_disabled {
        return Err(laravel::abort(401));
    }
    if hash::needs_rehash(&user.password) {
        update!(user { password: &credentials.pw, last_login_at: laravel::now() }).await?;
    } else {
        update!(user { last_login_at: laravel::now() }).await?;
    }

    let header = request.header("authorization").or(request.header("x-emby-authorization")).unwrap_or_default();
    let field = |name| auth::field(header, name).unwrap_or_default();
    let token = laravel::str::random(32);
    Device::query().filter(Device::user_id.eq(user.id) & Device::device_id.eq(field("DeviceId"))).delete().await?;
    create!(Device {
        user_id: user.id,
        access_token: auth::hash(&token),
        device_id: field("DeviceId"),
        device_name: field("Device"),
        app_name: field("Client"),
        app_version: field("Version"),
        last_activity_at: laravel::now(),
    })
    .await?;

    Ok(Json(Pascal(json!({
        "user": UserResource::new(&user, &server.id),
        "session_info": { "user_id": user.id.simple().to_string(), "user_name": user.name, "device_id": field("DeviceId"),
            "device_name": field("Device"), "client": field("Client"), "application_version": field("Version"), "server_id": server.id },
        "access_token": token,
        "server_id": server.id,
    }))))
}

pub async fn me(Authenticated(user): Authenticated<User>, server: Section<Server>) -> Json<Pascal<Value>> {
    Json(Pascal(json!(UserResource::new(&user, &server.id))))
}

/// `GET /Users/{id}`: a user may read only themselves unless admin.
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let user = if id == me.id { me } else if me.is_admin { User::find(id).await?.or_abort(404)? } else { return Err(laravel::abort(403)) };
    Ok(Json(Pascal(json!(UserResource::new(&user, &server.id)))))
}

/// `GET /Users/Public`: Jellyfin lists visible users on the login screen; we hide them all.
pub async fn public() -> Json<Value> {
    Json(json!([]))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct PasswordChange {
    #[serde(default)]
    current_pw: String,
    #[serde(default)]
    new_pw: String,
}

#[laravel::query]
pub struct UserChoice {
    user_id: Option<String>,
}

/// `POST /Users/Password?userId=`: a user changes their own password with the current one; an admin sets anyone's.
pub async fn password(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, request: Request) -> laravel::Result<StatusCode> {
    let change: PasswordChange = request.parse()?;
    let id = choice.user_id.map_or(Some(me.id), |id| resources::parse_id(&id)).or_abort(404)?;
    let mut user = if id == me.id { me.clone() } else if me.is_admin { User::find(id).await?.or_abort(404)? } else { return Err(laravel::abort(403)) };
    if !me.is_admin || id == me.id {
        user.upgrade_imported_password(&change.current_pw).await?;
        if !hash::check(&change.current_pw, &user.password).await {
            return Err(laravel::abort(403));
        }
    }
    update!(user { password: &change.new_pw }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Sessions/Logout`: forgets the device token of this request.
pub async fn logout(request: Request) -> laravel::Result<StatusCode> {
    let token = auth::token(&request).or_abort(401)?;
    Device::query().filter(Device::access_token.eq(auth::hash(&token))).delete().await?;
    Ok(StatusCode::NO_CONTENT)
}
