//! Playback: the media source a client starts from, the file itself, and the position reports.

use http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources;
use crate::models::{Item, User, UserItem};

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
    let media = item.media.clone().unwrap_or_default();
    let mut source = resources::media_source(&item);
    source["video_type"] = json!("VideoFile");
    source["transcoding_sub_protocol"] = json!("http");
    source["required_http_headers"] = json!({});
    source["formats"] = json!([]);
    source["default_audio_stream_index"] = json!(default_stream(&media, "Audio"));
    source["default_subtitle_stream_index"] = json!(default_stream(&media, "Subtitle"));
    Ok(Json(Pascal(json!({ "media_sources": [source], "play_session_id": laravel::str::random(32) }))))
}

/// The index of the default stream of a kind, else of the first one, else -1.
fn default_stream(media: &Value, kind: &str) -> i64 {
    let streams: Vec<&Value> = media["streams"].as_array().into_iter().flatten().filter(|s| s["type"] == kind).collect();
    let stream = streams.iter().copied().find(|s| s["is_default"] == true).or(streams.first().copied());
    stream.and_then(|s| s["index"].as_i64()).unwrap_or(-1)
}

/// `GET /videos/{id}/stream[.{container}]`: the file as stored, with byte ranges for seeking.
pub async fn stream(Params(id): Params<String>) -> laravel::Result<Response> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let item = Item::find(id).await?.or_abort(404)?;
    let path = item.path.as_deref().or_abort(404)?;
    let content_type = match item.media.as_ref().and_then(|m| m["container"].as_str()) {
        Some("mkv") => "video/x-matroska",
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("avi") => "video/x-msvideo",
        _ => "application/octet-stream",
    };
    Ok(storage::disk("media")?.response(path)?.content_type(content_type).into_response())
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

/// Stores a report on the user's row for the item, creating the row on first report.
async fn save(user: &User, report: &Report, stopped: bool) -> laravel::Result<()> {
    let item_id = resources::parse_id(&report.item_id).or_abort(404)?;
    let item = Item::find(item_id).await?.or_abort(404)?;
    let mut row = match UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item_id)).await? {
        Some(row) => row,
        None => create!(UserItem { user_id: user.id, item_id: item_id }).await?,
    };
    let mut seconds = report.position_ticks.map_or(row.position_seconds as i64, |ticks| ticks / resources::TICKS);
    let runtime = item.runtime_seconds.unwrap_or(0) as i64;
    let (mut played, mut play_count) = (row.played, row.play_count);
    if stopped && runtime > 0 {
        if seconds * 10 >= runtime * 9 {
            (played, play_count, seconds) = (true, play_count + 1, 0);
        } else if seconds * 20 < runtime {
            seconds = 0;
        }
    }
    let audio = report.audio_stream_index.or(row.audio_stream_index);
    let subtitle = report.subtitle_stream_index.or(row.subtitle_stream_index);
    update!(row { position_seconds: seconds as i32, played: played, play_count: play_count, last_played_at: laravel::now(), audio_stream_index: audio, subtitle_stream_index: subtitle }).await?;
    Ok(())
}
