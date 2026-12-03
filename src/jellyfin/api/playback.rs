//! Playback: the media source a client starts from, the file itself, and the position reports.

use http::StatusCode;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources;
use crate::models::{Item, Playback, User, UserItem};

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct Report {
    item_id: String,
    position_ticks: Option<i64>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
}

/// `GET|POST /items/{id}/playback_info`: the item's one file as a media source. The body is ignored.
pub async fn info(Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let item = Item::find(id).await?.or_abort(404)?;
    let mut source = resources::media_source(&item);
    source["required_http_headers"] = json!({});
    source["formats"] = json!([]);
    Ok(Json(Pascal(json!({ "media_sources": [source], "play_session_id": laravel::str::random(32) }))))
}

/// `GET /videos/{id}/stream[.{container}]`: the file as stored, with byte ranges for seeking.
pub async fn stream(Params(id): Params<String>) -> laravel::Result<Response> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let item = Item::find(id).await?.or_abort(404)?;
    item.stream()
}

/// `GET /videos/{id}/stream.{container}`: the container in the path is only a hint for players.
pub async fn stream_as(Params((id, _)): Params<(String, String)>) -> laravel::Result<Response> {
    stream(Params(id)).await
}

/// `POST /sessions/playing`: the item started.
pub async fn start(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    save(&user, &request.parse()?, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/playing/progress`: the position moved.
pub async fn progress(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    save(&user, &request.parse()?, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/playing/stopped`: the item was left, so it may count as played.
pub async fn stopped(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    save(&user, &request.parse()?, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/playing/ping`: keeps the session alive; nothing to store.
pub async fn ping() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Stores a report on the user's row for the item.
async fn save(user: &User, report: &Report, stopped: bool) -> laravel::Result<()> {
    let item = Item::find(resources::parse_id(&report.item_id).or_abort(404)?).await?.or_abort(404)?;
    let seconds = report.position_ticks.map(|ticks| ticks / resources::TICKS);
    UserItem::record(user.id, &item, Playback { seconds, audio_stream_index: report.audio_stream_index, subtitle_stream_index: report.subtitle_stream_index, stopped }).await?;
    Ok(())
}
