//! What a Quick Connect request answers: its state as the client reads it, and the check that Quick Connect is on.

use serde::Serialize;

use larafin_accounts::{Pending, available};
use larafin_json::Json;

/// What the client gets back while it waits for approval, keys as Jellyfin writes them.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Status {
    device_id: String,
    device_name: String,
    app_name: String,
    app_version: String,
    authenticated: bool,
    secret: String,
    code: String,
    date_added: String,
}

pub(crate) fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

pub(crate) fn result(secret: &str, pending: &Pending) -> Status {
    let client = &pending.client;
    Status {
        device_id: client.device_id.clone(),
        device_name: client.device_name.clone(),
        app_name: client.app_name.clone(),
        app_version: client.app_version.clone(),
        authenticated: pending.user.is_some(),
        secret: secret.to_owned(),
        code: pending.code.clone(),
        date_added: laravel::time::Timestamp::from_second(pending.added).map(|t| t.to_string()).unwrap_or_default(),
    }
}

/// `GET /quick_connect/enabled`
pub async fn enabled() -> laravel::Result<Json<bool>> {
    Ok(Json(available().await?))
}

pub(crate) async fn active() -> laravel::Result<()> {
    if available().await? { Ok(()) } else { Err(laravel::abort(401)) }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    pub(crate) secret: String,
}
