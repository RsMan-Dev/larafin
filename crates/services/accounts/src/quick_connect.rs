//! Quick Connect: a new client shows a code, a signed-in user approves it, the client signs in with its secret.

use laravel::cache;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use larafin_db::User;

use crate::token_cache::forget;

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Client {
    pub device_id: String,
    pub device_name: String,
    pub app_name: String,
    pub app_version: String,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Pending {
    pub code: String,
    pub client: Client,
    pub added: i64,
    pub user: Option<Uuid>,
}

/// The dashboard's `QuickConnectAvailable`; Jellyfin refuses every Quick Connect step with 401 while it is off.
pub async fn available() -> laravel::Result<bool> {
    let system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    Ok(system["QuickConnectAvailable"].as_bool().unwrap_or(true))
}

/// The enabled user who approved `secret`, once: the secret is then spent.
pub async fn redeem(secret: &str) -> laravel::Result<Option<User>> {
    if !available().await? {
        return Ok(None);
    }
    let key = format!("quick-connect:{secret}");
    // An unapproved secret stays for the client still polling; an approved one is taken once, even by two racing sign-ins.
    let Some(Pending { user: Some(_), .. }) = cache::get::<Pending>(&key).await? else { return Ok(None) };
    let Some(Pending { user: Some(id), code, .. }) = cache::pull::<Pending>(&key).await? else { return Ok(None) };
    let Some(mut user) = User::find(id).await?.filter(|u| !u.is_disabled) else { return Ok(None) };
    cache::forget(&format!("quick-connect:code:{code}")).await?;
    laravel::model::update!(user { last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    forget().await?;
    Ok(Some(user))
}
