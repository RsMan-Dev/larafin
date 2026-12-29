use laravel::axum::body::Bytes;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_json::Json;
use larafin_media_answers::media;
use larafin_openapi::UseApi;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct UtcTime {
    request_reception_time: String,
    response_transmission_time: String,
}

/// `GET /get_utc_time`
pub async fn utc_time() -> Json<UtcTime> {
    let received = laravel::now().timestamp().to_string();
    let sent = laravel::now().timestamp().to_string();
    Json(UtcTime { request_reception_time: received, response_transmission_time: sent })
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ClientLog {
    file_name: String,
}

/// `POST /client_log/document`: the client's log goes to ours.
pub async fn client_log(Authenticated(user): Authenticated<User>, UseApi(body, _): UseApi<Bytes, media::Text>) -> laravel::Result<Json<ClientLog>> {
    let system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    if system["AllowClientLogUpload"].as_bool() == Some(false) {
        return Err(laravel::abort(403));
    }
    // Jellyfin's `MaxDocumentSize`.
    if body.len() > 1_000_000 {
        return Err(laravel::abort(413));
    }
    let name = format!("upload_{}_{}.log", user.name, laravel::now().timestamp().as_second());
    tracing::info!(file = %name, log = %String::from_utf8_lossy(&body), "client log");
    Ok(Json(ClientLog { file_name: name }))
}
