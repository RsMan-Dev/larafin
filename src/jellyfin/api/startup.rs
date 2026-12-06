//! jellyfin-web's first-run wizard, open without a token until the first account exists.

use laravel::auth::RequestGuard;
use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::auth::DeviceTokens;
use crate::models::{User, UserPolicy};

#[laravel::input]
#[validate(anyone)]
#[serde(rename_all = "PascalCase")]
pub struct FirstUser {
    name: String,
    #[serde(default)]
    password: String,
}

async fn first_run() -> laravel::Result<bool> {
    Ok(User::query().count().await? == 0)
}

const RUNNING: &str = "StartupWizardRunning";

/// True while the web wizard may still be shown: no account yet, or the wizard that created it has not reached its end.
pub async fn pending(server: &Server) -> laravel::Result<bool> {
    Ok(first_run().await? || dashboard::section("system", server).await?[RUNNING].as_bool().unwrap_or(false))
}

async fn mark_running(server: &Server, running: bool) -> laravel::Result<()> {
    let mut system = dashboard::section("system", server).await?;
    system[RUNNING] = running.into();
    dashboard::save("system", &system).await
}

/// Open until the first account exists, then to administrators only, as Jellyfin's `FirstTimeSetupOrElevated`; true while no account exists.
async fn open(request: &Request) -> laravel::Result<bool> {
    if first_run().await? {
        return Ok(true);
    }
    match DeviceTokens.user(request).await? {
        Some(me) if me.is_admin => Ok(false),
        Some(_) => Err(laravel::abort(403)),
        None => Err(laravel::abort(401)),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Language {
    server_name: String,
    #[serde(rename = "UICulture")]
    ui_culture: Value,
    metadata_country_code: Value,
    preferred_metadata_language: Value,
}

/// `GET /Startup/Configuration`
// Value: the stored system section is free-form, so each language field is sent back exactly as stored.
pub async fn configuration(server: Section<Server>, request: Request) -> laravel::Result<Json<Language>> {
    open(&request).await?;
    let system = dashboard::section("system", &server).await?;
    Ok(Json(Language { server_name: system["ServerName"].as_str().unwrap_or_default().to_owned(), ui_culture: system["UICulture"].clone(), metadata_country_code: system["MetadataCountryCode"].clone(), preferred_metadata_language: system["PreferredMetadataLanguage"].clone() }))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct LanguageUpdate {
    server_name: Option<String>,
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

/// `POST /Startup/Configuration`: the three language fields, into the system settings.
pub async fn update_configuration(server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    open(&request).await?;
    let body: LanguageUpdate = request.parse()?;
    let mut system = dashboard::section("system", &server).await?;
    for (key, value) in [("ServerName", body.server_name), ("UICulture", body.ui_culture), ("MetadataCountryCode", body.metadata_country_code), ("PreferredMetadataLanguage", body.preferred_metadata_language)] {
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
    name: String,
}

/// `GET /Startup/User` and `/Startup/FirstUser`: the first account's name. Jellyfin pre-creates one; we create it on the POST, so before it the name is empty.
pub async fn user(request: Request) -> laravel::Result<Json<StartupUser>> {
    open(&request).await?;
    let first = User::query().order_by(User::created_at).first().await?;
    Ok(Json(StartupUser { name: first.map(|u| u.name).unwrap_or_default() }))
}

/// `POST /Startup/User`: the first account, an administrator.
pub async fn store_user(server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    let first = open(&request).await?;
    let input: FirstUser = request.parse()?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err(laravel::abort(400));
    }
    if !first {
        // Like Jellyfin once set up: the wizard renames the first account and changes its password, it creates none.
        let mut user = User::query().order_by(User::created_at).first().await?.or_abort(404)?;
        update!(user { name: name }).await?;
        if !input.password.is_empty() {
            update!(user { password: &input.password }).await?;
        }
        return Ok(StatusCode::NO_CONTENT);
    }
    // Jellyfin's first user may delete media and control other users' sessions.
    let policy = UserPolicy { enable_content_deletion: true, enable_remote_control_of_other_users: true, ..UserPolicy::default() };
    create!(User { name: name, password: &input.password, is_admin: true, policy: policy }).await?;
    mark_running(&server, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Startup/RemoteAccess`: nothing to apply, the server always answers remote clients.
pub async fn done() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// `POST /Startup/Complete`: closes the web wizard; open to all, since it only ever closes.
pub async fn complete(server: Section<Server>) -> laravel::Result<StatusCode> {
    mark_running(&server, false).await?;
    Ok(StatusCode::NO_CONTENT)
}
