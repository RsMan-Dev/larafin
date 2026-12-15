//! jellyfin-web's first-run wizard, open without a token until the first account exists.

use crate::jellyfin::configuration::ServerConfiguration;
use laravel::auth::RequestGuard;
use laravel::config::Section;
use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Valid, ValidatesRequest};
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::auth::DeviceTokens;
use crate::models::{User, UserPolicy};

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct FirstUser {
    name: Option<String>,
    #[serde(default)]
    password: String,
}

impl ValidatesRequest for FirstUser {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        open(request).await?;
        Ok(true)
    }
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
pub(crate) async fn open(request: &Request) -> laravel::Result<bool> {
    if first_run().await? {
        return Ok(true);
    }
    match DeviceTokens.user(request).await? {
        Some(me) if me.is_admin => Ok(false),
        Some(_) => Err(laravel::abort(403)),
        None => Err(laravel::abort(401)),
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct StartupConfiguration {
    server_name: String,
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

/// `GET /Startup/Configuration`
pub async fn configuration(server: Section<Server>, request: Request) -> laravel::Result<Json<StartupConfiguration>> {
    open(&request).await?;
    let system: ServerConfiguration = serde_json::from_value(dashboard::section("system", &server).await?)?;
    Ok(Json(StartupConfiguration { server_name: system.server_name.unwrap_or_default(), ui_culture: system.ui_culture, metadata_country_code: system.metadata_country_code, preferred_metadata_language: system.preferred_metadata_language }))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LanguageUpdate {
    server_name: Option<String>,
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

impl ValidatesRequest for LanguageUpdate {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        open(request).await?;
        Ok(true)
    }
}

/// `POST /Startup/Configuration`: the three language fields, into the system settings.
pub async fn update_configuration(server: Section<Server>, Valid(body): Valid<LanguageUpdate>) -> laravel::Result<NoContent> {
    let mut system = dashboard::section("system", &server).await?;
    // Jellyfin writes every field, an omitted one as an empty string.
    for (key, value) in [("ServerName", body.server_name), ("UICulture", body.ui_culture), ("MetadataCountryCode", body.metadata_country_code), ("PreferredMetadataLanguage", body.preferred_metadata_language)] {
        system[key] = value.unwrap_or_default().into();
    }
    dashboard::save("system", &system).await?;
    Ok(NoContent)
}

#[derive(Serialize, schemars::JsonSchema)]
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
pub async fn store_user(server: Section<Server>, Valid(input): Valid<FirstUser>) -> laravel::Result<NoContent> {
    let name = input.name.as_deref().map(str::trim);
    // Two wizards posting at once would both see no account and create two administrators.
    laravel::cache::lock("startup-user", 30.seconds())?.block(10.seconds()).get(|| create_first(&server, name, &input.password)).await?;
    Ok(NoContent)
}

async fn create_first(server: &Server, name: Option<&str>, password: &str) -> laravel::Result<()> {
    if !first_run().await? {
        // Like Jellyfin once set up: the wizard renames the first account and sets its password, once; it creates none.
        let mut user = User::query().order_by(User::created_at).first().await?.or_abort(404)?;
        if !user.password.as_ref().is_empty() {
            return Err(laravel::abort(403));
        }
        if password.trim().is_empty() {
            return Err(laravel::abort(400));
        }
        // Jellyfin renames only when the name differs, ignoring case, and keeps it when the wizard leaves it out.
        let name = match name {
            Some(name) if !name.eq_ignore_ascii_case(&user.name) => name.to_owned(),
            _ => user.name.clone(),
        };
        update!(user { name: name, password: password }).await?;
        crate::jellyfin::password::keep(&mut user, password).await?;
        crate::jellyfin::auth::forget();
        return Ok(());
    }
    let Some(name) = name.filter(|name| !name.is_empty()) else { return Err(laravel::abort(400)) };
    if password.trim().is_empty() {
        return Err(laravel::abort(400));
    }
    // Jellyfin's first user may delete media and control other users' sessions.
    let policy = UserPolicy { enable_content_deletion: true, enable_remote_control_of_other_users: true, ..UserPolicy::default() };
    let mut user = create!(User { name: name, password: password, is_admin: true, policy: policy }).await?;
    crate::jellyfin::password::keep(&mut user, password).await?;
    mark_running(server, true).await
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct RemoteAccessBody {
    enable_remote_access: Option<bool>,
    enable_automatic_port_mapping: Option<bool>,
}

/// `POST /Startup/RemoteAccess`: sets the network's `EnableRemoteAccess`, as Jellyfin's `SetRemoteAccess` (an omitted one is false).
pub async fn done(server: Section<Server>, Valid(body): Valid<RemoteAccessBody>) -> laravel::Result<NoContent> {
    let mut network = dashboard::section("network", &server).await?;
    network["EnableRemoteAccess"] = body.enable_remote_access.unwrap_or(false).into();
    dashboard::save("network", &network).await?;
    Ok(NoContent)
}

/// `POST /Startup/Complete`: closes the web wizard; anonymous while it runs, then administrators only, as Jellyfin.
pub async fn complete(server: Section<Server>, request: Request) -> laravel::Result<NoContent> {
    if !pending(&server).await? {
        open(&request).await?;
    }
    mark_running(&server, false).await?;
    Ok(NoContent)
}
