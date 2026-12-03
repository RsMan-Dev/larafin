//! Remote control: commands sent to another session through its socket.

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::jellyfin::resources::{self, parse_id};
use crate::jellyfin::socket;
use crate::models::{Device, User};
use crate::policies::AdminPolicy;

/// The session's device row, if `me` may control it: its own, else an admin or a user allowed to control others.
async fn target(me: &User, session: &str) -> laravel::Result<i64> {
    let device = Device::find(session.parse::<i64>().ok().or_abort(404)?).await?.or_abort(404)?;
    let allowed = device.user_id == me.id || AdminPolicy::manage(me) || resources::policy(me)["enable_remote_control_of_other_users"] == true;
    allowed.then_some(device.id).or_abort(403)
}

async fn command(me: &User, session: &str, kind: &str, mut data: Value) -> laravel::Result<StatusCode> {
    let session = target(me, session).await?;
    data["controlling_user_id"] = json!(me.id.simple().to_string());
    socket::send(session, kind, data);
    Ok(StatusCode::NO_CONTENT)
}

fn ids(list: Option<&str>) -> Vec<String> {
    list.unwrap_or_default().split(',').filter_map(parse_id).map(|id| id.simple().to_string()).collect()
}

#[laravel::query]
pub struct PlayQuery {
    play_command: Option<String>,
    item_ids: Option<String>,
    start_position_ticks: Option<i64>,
    media_source_id: Option<String>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    start_index: Option<i32>,
}

/// `POST /sessions/{id}/playing`
pub async fn play(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<PlayQuery>) -> laravel::Result<StatusCode> {
    command(&me, &session, "Play", json!({ "play_command": q.play_command.unwrap_or_else(|| "PlayNow".into()), "item_ids": ids(q.item_ids.as_deref()),
        "start_position_ticks": q.start_position_ticks, "media_source_id": q.media_source_id, "audio_stream_index": q.audio_stream_index,
        "subtitle_stream_index": q.subtitle_stream_index, "start_index": q.start_index })).await
}

#[laravel::query]
pub struct SeekQuery {
    seek_position_ticks: Option<i64>,
}

/// `POST /sessions/{id}/playing/{command}`: pause, unpause, stop, seek, next track…
pub async fn playstate(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>, Query(q): Query<SeekQuery>) -> laravel::Result<StatusCode> {
    command(&me, &session, "Playstate", json!({ "command": name, "seek_position_ticks": q.seek_position_ticks })).await
}

/// `POST /sessions/{id}/system/{command}` and `/command/{command}`: a general command without arguments.
pub async fn named(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    command(&me, &session, "GeneralCommand", json!({ "name": name, "arguments": {} })).await
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct GeneralCommand {
    name: String,
    #[serde(default)]
    arguments: serde_json::Map<String, Value>,
}

/// `POST /sessions/{id}/command`: PascalCase argument keys go out unchanged.
pub async fn general(Authenticated(me): Authenticated<User>, Params(session): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let input: GeneralCommand = request.parse()?;
    command(&me, &session, "GeneralCommand", json!({ "name": input.name, "arguments": input.arguments })).await
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct MessageInput {
    header: Option<String>,
    text: String,
    timeout_ms: Option<i64>,
}

/// `POST /sessions/{id}/message`
pub async fn message(Authenticated(me): Authenticated<User>, Params(session): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let input: MessageInput = request.parse()?;
    command(&me, &session, "GeneralCommand", json!({ "name": "DisplayMessage",
        "arguments": { "header": input.header.unwrap_or_default(), "text": input.text, "timeout_ms": input.timeout_ms } })).await
}

#[laravel::query]
pub struct ViewingQuery {
    item_type: Option<String>,
    item_id: Option<String>,
    item_name: Option<String>,
}

/// `POST /sessions/{id}/viewing`: asks the session to show an item.
pub async fn viewing(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<ViewingQuery>) -> laravel::Result<StatusCode> {
    command(&me, &session, "GeneralCommand", json!({ "name": "DisplayContent",
        "arguments": { "item_id": q.item_id, "item_name": q.item_name, "item_type": q.item_type } })).await
}

/// `POST /sessions/viewing` and the additional users of a session: nothing kept.
// shortcut: what a client views and shared sessions are not stored; store them if the dashboard needs to show them.
pub async fn accepted(_: Authenticated<User>) -> StatusCode {
    StatusCode::NO_CONTENT
}
