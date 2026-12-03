//! Remote control: commands sent to another session through its socket.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use laravel::config::Section;
use laravel::prelude::*;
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

/// What each session shows and who else uses it, kept in memory like the open sockets.
#[derive(Default)]
struct Shared {
    viewing: HashMap<i64, Value>,
    users: HashMap<i64, Vec<Value>>,
}

static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Default::default);

/// The item a session shows, as `/Items` renders it; null when none.
pub fn now_viewing_of(session: i64) -> Value {
    SHARED.lock().unwrap().viewing.get(&session).cloned().unwrap_or(Value::Null)
}

/// `{ UserId, UserName }` for each user added to a session.
pub fn additional_users_of(session: i64) -> Vec<Value> {
    SHARED.lock().unwrap().users.get(&session).cloned().unwrap_or_default()
}

/// `POST /sessions/viewing`: the caller's session now shows the item.
pub async fn now_viewing(Authenticated(me): Authenticated<User>, server: Section<Server>, Query(q): Query<ViewingQuery>, request: Request) -> laravel::Result<StatusCode> {
    let session = auth::device(&request).await?.id;
    let item = match q.item_id.as_deref().and_then(parse_id) {
        Some(id) => Item::find(id).await?,
        None => None,
    };
    let shown = match item {
        Some(item) => listing::resources(std::slice::from_ref(&item), &me, &server.id).await?.into_iter().next().unwrap_or_default(),
        None => Value::Null,
    };
    SHARED.lock().unwrap().viewing.insert(session, shown);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/{id}/user/{user_id}`: adds a user to a session `me` may control.
pub async fn add_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    let session = target(&me, &session).await?;
    let user = User::find(parse_id(&user).or_abort(404)?).await?.or_abort(404)?;
    let entry = json!({ "user_id": user.id.simple().to_string(), "user_name": user.name });
    let mut shared = SHARED.lock().unwrap();
    let users = shared.users.entry(session).or_default();
    users.retain(|u| u["user_id"] != entry["user_id"]);
    users.push(entry);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /sessions/{id}/user/{user_id}`
pub async fn remove_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    let session = target(&me, &session).await?;
    let user = parse_id(&user).or_abort(404)?.simple().to_string();
    SHARED.lock().unwrap().users.entry(session).or_default().retain(|u| u["user_id"] != user);
    Ok(StatusCode::NO_CONTENT)
}
