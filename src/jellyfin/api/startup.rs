//! jellyfin-web's first-run wizard, open without a token until the first account exists.

use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::pascal::Pascal;
use crate::models::User;

const LANGUAGE: [&str; 3] = ["UICulture", "MetadataCountryCode", "PreferredMetadataLanguage"];

#[laravel::input]
#[validate(anyone)]
#[serde(rename_all = "PascalCase")]
pub struct FirstUser {
    name: String,
    #[serde(default)]
    password: String,
}

async fn open() -> laravel::Result<()> {
    if User::query().count().await? > 0 {
        return Err(laravel::abort(403));
    }
    Ok(())
}

/// `GET /Startup/Configuration`
pub async fn configuration(server: Section<Server>) -> laravel::Result<Json<Value>> {
    open().await?;
    let system = dashboard::section("system", &server).await?;
    Ok(Json(LANGUAGE.iter().map(|k| (k.to_string(), system[k].clone())).collect()))
}

/// `POST /Startup/Configuration`: the three language fields, into the system settings.
pub async fn update_configuration(server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    open().await?;
    let body: Value = request.parse()?;
    let mut system = dashboard::section("system", &server).await?;
    for key in LANGUAGE.iter().filter(|k| body[**k].is_string()) {
        system[*key] = body[*key].clone();
    }
    dashboard::save("system", &system).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /Startup/User`: Jellyfin pre-creates a user; we create it on the POST, so the name is empty.
pub async fn user() -> laravel::Result<Json<Pascal<Value>>> {
    open().await?;
    Ok(Json(Pascal(json!({ "name": "", "password": "" }))))
}

/// `POST /Startup/User`: the first account, an administrator.
pub async fn store_user(input: Valid<FirstUser>) -> laravel::Result<StatusCode> {
    open().await?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err(laravel::abort(400));
    }
    create!(User { name: name, password: &input.password, is_admin: true }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Startup/RemoteAccess` and `/Startup/Complete`: nothing to apply; the wizard ends with the account.
pub async fn done() -> StatusCode {
    StatusCode::NO_CONTENT
}
