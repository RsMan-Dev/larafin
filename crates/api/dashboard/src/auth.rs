//! The sign-in providers Jellyfin lists, and the API keys an administrator makes for an app.

use laravel::http::NoContent;
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::{AdminPolicy, Device, User};
use larafin_item_resources::Page;
use larafin_json::Json;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct AuthProvider {
    name: &'static str,
    id: &'static str,
}

/// `GET /Auth/Providers` and `/Auth/PasswordResetProviders`: Jellyfin's built-in ones, the only kind we have.
pub async fn auth_providers(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<AuthProvider>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(vec![AuthProvider { name: "Default", id: "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider" }]))
}

pub async fn reset_providers(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<AuthProvider>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(vec![AuthProvider { name: "Default Password Reset Provider", id: "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider" }]))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewKey {
    app: Option<String>,
}

async fn keys() -> laravel::Result<Vec<Device>> {
    Device::query().filter(Device::api_key.is_not_null()).order_by(Device::created_at).get().await
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ApiKey {
    id: i64,
    access_token: Option<String>,
    app_name: String,
    date_created: String,
    date_last_activity: Option<String>,
}

/// `GET /Auth/Keys`: each key acts as the admin who created it.
pub async fn api_keys(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Page<ApiKey>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let items: Vec<ApiKey> = keys().await?.iter().map(|d| ApiKey { id: d.id, access_token: d.api_key.as_deref().map(|k| k.to_string()), app_name: d.app_name.clone(),
        date_created: d.created_at.to_string(), date_last_activity: d.last_activity_at.map(|t| t.to_string()) }).collect();
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items, owner_id: None }))
}

/// `POST /Auth/Keys?app=`
pub async fn api_key_store(Authenticated(me): Authenticated<User>, Query(q): Query<NewKey>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let app = q.app.filter(|a| !a.trim().is_empty()).or_abort(400)?;
    let key = laravel::str::random(32);
    create!(Device { user_id: me.id, access_token: larafin_accounts::hash(&key), device_id: format!("api-key-{}", &key[..8]), device_name: &app, app_name: &app, app_version: "", api_key: key }).await?;
    Ok(NoContent)
}

/// `DELETE /Auth/Keys/{key}`
pub async fn api_key_destroy(Authenticated(me): Authenticated<User>, Params(key): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // The key is stored encrypted; its hash is the row's token.
    // Unknown keys are not an error, as in Jellyfin.
    if let Some(device) = Device::first_where(Device::api_key.is_not_null() & Device::access_token.eq(larafin_accounts::hash(&key))).await? {
        Device::query().filter(Device::id.eq(device.id)).delete().await?;
        larafin_accounts::forget().await?;
    }
    Ok(NoContent)
}
