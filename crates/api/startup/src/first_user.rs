//! The wizard's first account: its name and password, created on the first `POST`, or renamed and given a password when
//! the account already exists.

use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Valid, ValidatesRequest};
use serde::Serialize;

use larafin_accounts::{first_run, open};
use larafin_db::{User, UserPolicy};
use larafin_json::Json;

use crate::finish::mark_running;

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
pub async fn store_user(Valid(input): Valid<FirstUser>) -> laravel::Result<NoContent> {
    let name = input.name.as_deref().map(str::trim);
    // Two wizards posting at once would both see no account and create two administrators.
    laravel::cache::lock("startup-user", 30.seconds())?.block(10.seconds()).get(|| create_first(name, &input.password)).await?;
    Ok(NoContent)
}

async fn create_first(name: Option<&str>, password: &str) -> laravel::Result<()> {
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
        larafin_accounts::keep(&mut user, password).await?;
        larafin_accounts::forget().await?;
        return Ok(());
    }
    let Some(name) = name.filter(|name| !name.is_empty()) else { return Err(laravel::abort(400)) };
    if password.trim().is_empty() {
        return Err(laravel::abort(400));
    }
    // Jellyfin's first user may delete media and control other users' sessions.
    let policy = UserPolicy { enable_content_deletion: true, enable_remote_control_of_other_users: true, ..UserPolicy::default() };
    let mut user = create!(User { name: name, password: password, is_admin: true, policy: policy }).await?;
    larafin_accounts::keep(&mut user, password).await?;
    mark_running(true).await
}
