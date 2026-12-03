use laravel::config::Section;
use laravel::hash;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, UserResource};
use crate::jellyfin::{auth, password};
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
    let imported = user.password.as_str().starts_with("$PBKDF2");
    let valid = if imported {
        password::verify(user.password.as_str(), &credentials.pw)
    } else {
        hash::check(&credentials.pw, &user.password).await
    };
    if !valid || user.is_disabled {
        return Err(laravel::abort(401));
    }
    if imported || hash::needs_rehash(&user.password) {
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
