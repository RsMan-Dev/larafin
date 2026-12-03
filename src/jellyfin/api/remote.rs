//! Remote control: commands sent to another session through its socket.

use laravel::cache;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::listing;
use crate::jellyfin::auth;
use crate::jellyfin::resources::{self, parse_id};
use crate::jellyfin::socket;
use crate::models::{Device, Item, User};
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

/// A user added to a session, as the dashboard shows it.
#[derive(Serialize, Deserialize)]
pub struct SessionUser {
    user_id: String,
    user_name: String,
}

fn key(session: i64, what: &str) -> String {
    format!("session:{session}:{what}")
}

/// The item a session shows, as `/Items` renders it for `me`; null when none.
pub async fn now_viewing_of(session: i64, me: &User, server: &Server) -> laravel::Result<Value> {
    let Some(id) = cache::get::<Uuid>(&key(session, "viewing")).await? else { return Ok(Value::Null) };
    let Some(item) = Item::find(id).await? else { return Ok(Value::Null) };
    Ok(listing::resources(std::slice::from_ref(&item), me, &server.id).await?.into_iter().next().unwrap_or_default())
}

/// The users added to a session.
pub async fn additional_users_of(session: i64) -> laravel::Result<Vec<SessionUser>> {
    Ok(cache::get(&key(session, "users")).await?.unwrap_or_default())
}

/// `POST /sessions/viewing`: the caller's session now shows the item.
pub async fn now_viewing(Authenticated(_): Authenticated<User>, Query(q): Query<ViewingQuery>, request: Request) -> laravel::Result<StatusCode> {
    let session = auth::device(&request).await?.id;
    match q.item_id.as_deref().and_then(parse_id) {
        Some(id) => cache::put(&key(session, "viewing"), id, 1.day()).await?,
        None => {
            cache::forget(&key(session, "viewing")).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/{id}/user/{user_id}`: adds a user to a session `me` may control.
pub async fn add_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    let session = target(&me, &session).await?;
    let user = User::find(parse_id(&user).or_abort(404)?).await?.or_abort(404)?;
    let entry = SessionUser { user_id: user.id.simple().to_string(), user_name: user.name };
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != entry.user_id);
    users.push(entry);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /sessions/{id}/user/{user_id}`
pub async fn remove_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    let session = target(&me, &session).await?;
    let user = parse_id(&user).or_abort(404)?.simple().to_string();
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != user);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(StatusCode::NO_CONTENT)
}
