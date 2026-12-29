//! Remote control: commands sent to another session through its socket.

use laravel::validation::{Valid, ValidRequest};
use std::collections::{BTreeMap, HashMap};

use laravel::cache;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use larafin_settings::{Server, server_id};
use crate::jellyfin::api::dashboard::{Capabilities, PlayState, QueueItem};
use crate::jellyfin::api::listing;
use crate::jellyfin::item_attributes::ItemView;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::{auth, defaults};
use crate::jellyfin::resources::{self, csv_ids, parse_id};
use larafin_sockets::Sockets;
use crate::models::{Device, Item, User};
use crate::policies::AdminPolicy;

/// The session's device row, if `me` may control it: its own, else an admin or a user allowed to control others.
async fn target(me: &User, session: &str) -> laravel::Result<i64> {
    let device = Device::find(session.parse::<i64>().ok().or_abort(404)?).await?.or_abort(404)?;
    let mut allowed = device.user_id == me.id || AdminPolicy::manage(me) || resources::policy(me).enable_remote_control_of_other_users;
    if !allowed {
        // SessionInfo.ContainsUser: a user added to the session may drive it too.
        let added: Vec<SessionUser> = cache::get(&key(device.id, "users")).await?.unwrap_or_default();
        allowed = added.iter().any(|u| u.user_id == me.id.simple().to_string());
    }
    allowed.then_some(device.id).or_abort(403)
}

/// What a command carries to the session: its arguments, and who sent it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Sent<T: Serialize> {
    #[serde(flatten)]
    args: T,
    controlling_user_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct General<T: Serialize> {
    name: String,
    arguments: T,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Play {
    play_command: String,
    item_ids: Vec<String>,
    start_position_ticks: Option<i64>,
    media_source_id: Option<String>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    start_index: Option<i32>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Playstate {
    command: String,
    seek_position_ticks: Option<i64>,
}

const PLAY_COMMANDS: [&str; 5] = ["PlayNow", "PlayNext", "PlayLast", "PlayInstantMix", "PlayShuffle"];
const PLAYSTATE_COMMANDS: [&str; 9] = ["Stop", "Pause", "Unpause", "NextTrack", "PreviousTrack", "Seek", "Rewind", "FastForward", "PlayPause"];
const GENERAL_COMMANDS: [&str; 43] = ["MoveUp", "MoveDown", "MoveLeft", "MoveRight", "PageUp", "PageDown", "PreviousLetter", "NextLetter", "ToggleOsd", "ToggleContextMenu",
    "Select", "Back", "TakeScreenshot", "SendKey", "SendString", "GoHome", "GoToSettings", "VolumeUp", "VolumeDown", "Mute", "Unmute", "ToggleMute", "SetVolume",
    "SetAudioStreamIndex", "SetSubtitleStreamIndex", "ToggleFullscreen", "DisplayContent", "GoToSearch", "DisplayMessage", "SetRepeatMode", "ChannelUp", "ChannelDown",
    "Guide", "ToggleStats", "PlayMediaSource", "PlayTrailers", "SetShuffleQueue", "PlayState", "PlayNext", "ToggleOsdMenu", "Play", "SetMaxStreamingBitrate", "SetPlaybackOrder"];

/// The name is one of Jellyfin's enum values, else 400 (the route or body does not bind).
fn known(list: &[&str], name: &str) -> laravel::Result<()> {
    list.contains(&name).then_some(()).or_abort(400)
}

async fn command(me: &User, session: &str, kind: &str, args: impl Serialize) -> laravel::Result<NoContent> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let session = target(me, session).await?;
    sockets.send(session, kind, Sent { args, controlling_user_id: me.id.simple().to_string() });
    Ok(NoContent)
}

fn ids(list: &str) -> Vec<String> {
    csv_ids(list).into_iter().map(|id| id.simple().to_string()).collect()
}

/// Has the session play `item` again from `position_ticks`, on the server's own initiative (`network::Verdict::restart`):
/// the player asks PlaybackInfo again and gets the stream at its cap. Native clients keep no track choice through it.
pub async fn restart(session: i64, user: Uuid, item: String, position_ticks: Option<i64>, media_source_id: Option<String>, audio_stream_index: Option<i32>, subtitle_stream_index: Option<i32>) -> laravel::Result<bool> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let args = Play { play_command: "PlayNow".to_owned(), item_ids: vec![item], start_position_ticks: position_ticks, media_source_id, audio_stream_index, subtitle_stream_index, start_index: None };
    Ok(sockets.send(session, "Play", Sent { args, controlling_user_id: user.simple().to_string() }))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayQuery {
    play_command: String,
    item_ids: String,
    start_position_ticks: Option<i64>,
    media_source_id: Option<String>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    start_index: Option<i32>,
}

/// `POST /sessions/{id}/playing`
pub async fn play(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<PlayQuery>) -> laravel::Result<NoContent> {
    known(&PLAY_COMMANDS, &q.play_command)?;
    let args = Play { play_command: q.play_command, item_ids: ids(&q.item_ids), start_position_ticks: q.start_position_ticks,
        media_source_id: q.media_source_id, audio_stream_index: q.audio_stream_index, subtitle_stream_index: q.subtitle_stream_index, start_index: q.start_index };
    command(&me, &session, "Play", args).await
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeekQuery {
    seek_position_ticks: Option<i64>,
}

/// `POST /sessions/{id}/playing/{command}`: pause, unpause, stop, seek, next track…
pub async fn playstate(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>, Query(q): Query<SeekQuery>) -> laravel::Result<NoContent> {
    known(&PLAYSTATE_COMMANDS, &name)?;
    command(&me, &session, "Playstate", Playstate { command: name, seek_position_ticks: q.seek_position_ticks }).await
}

/// `POST /sessions/{id}/system/{command}` and `/command/{command}`: a general command without arguments.
pub async fn named(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>) -> laravel::Result<NoContent> {
    known(&GENERAL_COMMANDS, &name)?;
    command(&me, &session, "GeneralCommand", General { name, arguments: std::collections::BTreeMap::<String, String>::new() }).await
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct GeneralCommand {
    name: String,
    #[serde(default)]
    arguments: std::collections::BTreeMap<String, String>,
}

/// `POST /sessions/{id}/command`: PascalCase argument keys go out unchanged.
pub async fn general(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Valid(input): Valid<GeneralCommand>) -> laravel::Result<NoContent> {
    known(&GENERAL_COMMANDS, &input.name)?;
    command(&me, &session, "GeneralCommand", General { name: input.name, arguments: input.arguments }).await
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MessageInput {
    #[schemars(extend("default" = ""))]
    header: Option<String>,
    text: String,
    timeout_ms: Option<i64>,
}

/// `POST /sessions/{id}/message`
pub async fn message(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Valid(input): Valid<MessageInput>) -> laravel::Result<NoContent> {
    let header = input.header.filter(|h| !h.trim().is_empty()).unwrap_or_else(|| "Message from Server".into());
    let mut arguments = BTreeMap::from([("Header".to_owned(), header), ("Text".to_owned(), input.text)]);
    if let Some(ms) = input.timeout_ms {
        arguments.insert("TimeoutMs".into(), ms.to_string());
    }
    command(&me, &session, "GeneralCommand", General { name: "DisplayMessage".into(), arguments }).await
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewingQuery {
    item_type: String,
    item_id: String,
    item_name: String,
}

/// `POST /sessions/{id}/viewing`: asks the session to show an item.
pub async fn viewing(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<ViewingQuery>) -> laravel::Result<NoContent> {
    let arguments = BTreeMap::from([("ItemId".to_owned(), q.item_id), ("ItemName".to_owned(), q.item_name), ("ItemType".to_owned(), q.item_type)]);
    command(&me, &session, "GeneralCommand", General { name: "DisplayContent".into(), arguments }).await
}

/// A user added to a session, as the dashboard shows it. Cached entries still carry the snake_case keys.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct SessionUser {
    #[serde(alias = "user_id")]
    pub(crate) user_id: String,
    #[serde(alias = "user_name")]
    user_name: String,
}

pub(crate) fn key(session: i64, what: &str) -> String {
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

/// Jellyfin's `InactiveSessionThreshold`: a session paused longer than that many minutes is told to stop.
pub async fn stop_inactive() -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let system = super::dashboard::section("system", laravel::config().section::<Server>()).await?;
    let minutes = system["InactiveSessionThreshold"].as_i64().unwrap_or(0);
    let open = sockets.sessions();
    if minutes <= 0 || open.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = open.iter().map(|(id, _)| *id).collect();
    let (_, _, _, playing) = session_state(&ids).await?;
    let now = laravel::now().timestamp().as_second();
    for ((session, user), playing) in open.into_iter().zip(playing) {
        if let Some(p) = playing.filter(|p| p.paused_at.is_some_and(|at| now - at > minutes * 60)) {
            let args = Playstate { command: "Stop".into(), seek_position_ticks: p.state.position_ticks };
            sockets.send(session, "Playstate", Sent { args, controlling_user_id: user.simple().to_string() });
        }
    }
    Ok(())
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

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesQuery {
    playable_media_types: Option<String>,
    supported_commands: Option<String>,
    #[serde(default)]
    supports_media_control: bool,
    #[serde(default = "defaults::yes")]
    supports_persistent_identifier: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdQuery {
    id: Option<String>,
}

/// The session the capabilities are reported for: the caller's own unless `id` names one it may control.
async fn reported_session(me: &User, id: Option<String>, request: &Request) -> laravel::Result<i64> {
    match id.filter(|id| !id.is_empty()) {
        Some(id) => target(me, &id).await,
        None => Ok(auth::session(request).await?.id),
    }
}

/// `POST /sessions/capabilities`: the session reports its capabilities as comma lists.
pub async fn capabilities(Authenticated(me): Authenticated<User>, Query(q): Query<CapabilitiesQuery>, Query(id): Query<IdQuery>, request: Request) -> laravel::Result<NoContent> {
    let list = |text: Option<String>| text.map(|t| larafin_media_source::csv(&t)).unwrap_or_default();
    let commands = list(q.supported_commands);
    commands.iter().try_for_each(|c| known(&GENERAL_COMMANDS, c))?;
    let reported = Capabilities {
        playable_media_types: list(q.playable_media_types),
        supported_commands: commands,
        supports_media_control: q.supports_media_control,
        supports_persistent_identifier: q.supports_persistent_identifier,
        device_profile: None,
    };
    remember(reported_session(&me, id.id, &request).await?, reported).await
}

/// `POST /sessions/capabilities/full`: the same, as a capabilities body.
pub async fn full_capabilities(Authenticated(me): Authenticated<User>, Query(id): Query<IdQuery>, input: ValidRequest<Capabilities>) -> laravel::Result<NoContent> {
    let (reported, request) = input.into_parts();
    // The profile a device registers is kept for it too, as a PlaybackInfo's is (`client`).
    if let Some(profile) = reported.device_profile.clone().and_then(|p| serde_json::from_value::<larafin_stream_decision::DeviceProfile>(p).ok())
        && let Ok(signed_in) = crate::jellyfin::auth::device(&request).await
    {
        crate::jellyfin::client::store(&signed_in.device_id, &profile).await?;
    }
    remember(reported_session(&me, id.id, &request).await?, reported).await
}

async fn remember(session: i64, reported: Capabilities) -> laravel::Result<NoContent> {
    cache::put(&key(session, "capabilities"), reported, 30.days()).await?;
    Ok(NoContent)
}

/// The item each session shows (`ids`), as `/Items` renders it for `me`; null when none.
pub async fn now_viewing_of(ids: &[Option<Uuid>], me: &User) -> laravel::Result<(ItemView, Vec<Option<Item>>)> {
    let wanted: Vec<Uuid> = ids.iter().flatten().copied().collect();
    let mut items = if wanted.is_empty() { Vec::new() } else { listing::eager(Item::query().filter(Item::id.is_in(&wanted)), &Shape::full(), me).get().await? };
    let view = listing::view(&mut items, me, server_id(), Shape::full()).await?;
    let by_id: HashMap<Uuid, Item> = items.into_iter().map(|i| (i.id, i)).collect();
    Ok((view, ids.iter().map(|id| id.and_then(|id| by_id.get(&id).cloned())).collect()))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportViewingQuery {
    session_id: Option<String>,
    item_id: String,
}

/// `POST /sessions/viewing`: the session (the caller's unless `sessionId` names one) now shows the item.
pub async fn now_viewing(Authenticated(me): Authenticated<User>, Query(q): Query<ReportViewingQuery>, request: Request) -> laravel::Result<NoContent> {
    let session = reported_session(&me, q.session_id, &request).await?;
    match parse_id(&q.item_id) {
        Some(id) => cache::put(&key(session, "viewing"), id, 1.day()).await?,
        None => {
            cache::forget(&key(session, "viewing")).await?;
        }
    }
    Ok(NoContent)
}

/// `POST /sessions/{id}/user/{user_id}`: adds a user to a session `me` may control.
pub async fn add_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let session = target(&me, &session).await?;
    let user = User::find(parse_id(&user).or_abort(404)?).await?.or_abort(404)?;
    if user.id != me.id {
        me.authorize(AdminPolicy::manage, ()).await?;
    }
    if Device::find(session).await?.or_abort(404)?.user_id == user.id {
        return Err(laravel::abort(400));
    }
    let entry = SessionUser { user_id: user.id.simple().to_string(), user_name: user.name };
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != entry.user_id);
    users.push(entry);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(NoContent)
}

/// `DELETE /sessions/{id}/user/{user_id}`
pub async fn remove_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let session = target(&me, &session).await?;
    let id = parse_id(&user).or_abort(404)?;
    if Device::find(session).await?.or_abort(404)?.user_id == id {
        return Err(laravel::abort(400));
    }
    let user = id.simple().to_string();
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != user);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(NoContent)
}
