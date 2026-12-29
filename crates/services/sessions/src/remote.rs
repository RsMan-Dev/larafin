//! Remote control: commands sent to another session through its socket, and what each session keeps in the cache.

use std::collections::HashMap;

use laravel::cache;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::report::{Capabilities, PlayState, QueueItem};
use larafin_db::{Item, User};
use larafin_ids::parse_id;
use larafin_item_resources::{ItemView, Shape};
use larafin_settings::server_id;
use larafin_sockets::Sockets;

/// What a command carries to the session: its arguments, and who sent it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Sent<T: Serialize> {
    #[serde(flatten)]
    pub args: T,
    pub controlling_user_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Play {
    pub play_command: String,
    pub item_ids: Vec<String>,
    pub start_position_ticks: Option<i64>,
    pub media_source_id: Option<String>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub start_index: Option<i32>,
}

/// Has the session play `item` again from `position_ticks`, on the server's own initiative (`larafin_link::Verdict::restart`):
/// the player asks PlaybackInfo again and gets the stream at its cap. Native clients keep no track choice through it.
pub async fn restart(session: i64, user: Uuid, item: String, position_ticks: Option<i64>, media_source_id: Option<String>, audio_stream_index: Option<i32>, subtitle_stream_index: Option<i32>) -> laravel::Result<bool> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let args = Play { play_command: "PlayNow".to_owned(), item_ids: vec![item], start_position_ticks: position_ticks, media_source_id, audio_stream_index, subtitle_stream_index, start_index: None };
    Ok(sockets.send(session, "Play", Sent { args, controlling_user_id: user.simple().to_string() }))
}

/// A user added to a session, as the dashboard shows it. Cached entries still carry the snake_case keys.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct SessionUser {
    #[serde(alias = "user_id")]
    pub user_id: String,
    #[serde(alias = "user_name")]
    pub user_name: String,
}

pub fn key(session: i64, what: &str) -> String {
    format!("session:{session}:{what}")
}

/// What a session plays, as its last report left it.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Playing {
    pub item: Uuid,
    pub state: PlayState,
    pub checked_in: String,
    // Entries cached before the queue existed have none.
    #[serde(default)]
    pub queue: Vec<QueueItem>,
    pub playlist_item_id: Option<String>,
    /// When the session paused, kept across its reports while it stays paused.
    #[serde(default)]
    pub paused_at: Option<i64>,
}

/// What each of `sessions` shows (its item id, if any), the users added to it, its capabilities and what it plays, read from the cache in one query.
pub async fn session_state(sessions: &[i64]) -> laravel::Result<(Vec<Option<Uuid>>, Vec<Vec<SessionUser>>, Vec<Capabilities>, Vec<Option<Playing>>)> {
    let keys: Vec<String> = ["viewing", "users", "capabilities", "playing"].iter().flat_map(|what| sessions.iter().map(move |s| key(*s, what))).collect();
    let mut values: Vec<Option<Value>> = cache::many(keys).await?;
    let playing = values.split_off(3 * sessions.len()).into_iter().map(|p| p.and_then(|p| serde_json::from_value(p).ok())).collect();
    let reported = values.split_off(2 * sessions.len());
    let users = values.split_off(sessions.len());
    let viewing = values.into_iter().map(|v| v.map(serde_json::from_value::<Uuid>).transpose()).collect::<Result<_, serde_json::Error>>()?;
    let users = users.into_iter().map(|u| u.map(serde_json::from_value::<Vec<SessionUser>>).transpose().map(Option::unwrap_or_default)).collect::<Result<_, serde_json::Error>>()?;
    let reported = reported.into_iter().map(|c| c.map(serde_json::from_value::<Capabilities>).transpose().map(Option::unwrap_or_default)).collect::<Result<_, serde_json::Error>>()?;
    Ok((viewing, users, reported, playing))
}

/// The item each session shows (`ids`), as `/Items` renders it for `me`; null when none.
pub(crate) async fn now_viewing_of(ids: &[Option<Uuid>], me: &User) -> laravel::Result<(ItemView, Vec<Option<Item>>)> {
    let wanted: Vec<Uuid> = ids.iter().flatten().copied().collect();
    let mut items = if wanted.is_empty() { Vec::new() } else { larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&wanted)), &Shape::full(), me).get().await? };
    let view = larafin_item_resources::view(&mut items, me, server_id(), Shape::full()).await?;
    let by_id: HashMap<Uuid, Item> = items.into_iter().map(|i| (i.id, i)).collect();
    Ok((view, ids.iter().map(|id| id.and_then(|id| by_id.get(&id).cloned())).collect()))
}

/// The users added to the caller's session (`AdditionalUsers`), as ids.
pub async fn session_users(request: &Request) -> laravel::Result<Vec<Uuid>> {
    let session = larafin_accounts::session(request).await?.id;
    let users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    Ok(users.iter().filter_map(|u| parse_id(&u.user_id)).collect())
}
