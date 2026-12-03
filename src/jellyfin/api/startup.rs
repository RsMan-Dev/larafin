//! jellyfin-web's first-run wizard, open without a token until the first account exists.

use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::models::User;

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

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Language {
    #[serde(rename = "UICulture")]
    ui_culture: Value,
    metadata_country_code: Value,
    preferred_metadata_language: Value,
}

/// `GET /Startup/Configuration`
// Value: the stored system section is free-form, so each language field is sent back exactly as stored.
pub async fn configuration(server: Section<Server>) -> laravel::Result<Json<Language>> {
    open().await?;
    let system = dashboard::section("system", &server).await?;
    Ok(Json(Language { ui_culture: system["UICulture"].clone(), metadata_country_code: system["MetadataCountryCode"].clone(), preferred_metadata_language: system["PreferredMetadataLanguage"].clone() }))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct LanguageUpdate {
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

/// `POST /Startup/Configuration`: the three language fields, into the system settings.
pub async fn update_configuration(server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    open().await?;
    let body: LanguageUpdate = request.parse()?;
    let mut system = dashboard::section("system", &server).await?;
    for (key, value) in [("UICulture", body.ui_culture), ("MetadataCountryCode", body.metadata_country_code), ("PreferredMetadataLanguage", body.preferred_metadata_language)] {
        if let Some(value) = value {
            system[key] = value.into();
        }
    }
    dashboard::save("system", &system).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct StartupUser {
    name: &'static str,
    password: &'static str,
}

/// `GET /Startup/User`: Jellyfin pre-creates a user; we create it on the POST, so the name is empty.
pub async fn user() -> laravel::Result<Json<StartupUser>> {
    open().await?;
    Ok(Json(StartupUser { name: "", password: "" }))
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
