//! `/sync_play/*`: each request acts on the caller's session group; the answer goes out on the sockets.

use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::validation::ValidRequest;

use crate::jellyfin::auth;
use crate::jellyfin::resources::{self, parse_id};
use laravel::container::Inject;
use larafin_syncplay::{Entry, Group, GroupInfo, SyncPlay};
use crate::models::User;

/// The caller's session, if its policy lets it use SyncPlay; `create` asks for the right to make groups.
async fn session(user: &User, request: &Request, create: bool) -> laravel::Result<i64> {
    let access = resources::policy(user).sync_play_access;
    if access == "None" || (create && access != "CreateAndJoinGroups") {
        return Err(laravel::abort(403));
    }
    Ok(auth::session(request).await?.id)
}

/// The caller's session while it is in a group: Jellyfin's `SyncPlayIsInGroup`, else 403.
async fn member(syncplay: &SyncPlay, user: &User, request: &Request) -> laravel::Result<i64> {
    let session = session(user, request, false).await?;
    syncplay.is_member(session).then_some(session).or_abort(403)
}

/// Applies `change` to the caller's group.
async fn act(syncplay: &SyncPlay, user: &User, request: &Request, change: impl FnOnce(&mut Group)) -> laravel::Result<NoContent> {
    syncplay.with(member(syncplay, user, request).await?, change);
    Ok(NoContent)
}

fn ids(list: Vec<String>) -> Vec<String> {
    list.iter().filter_map(|i| parse_id(i)).map(|i| i.simple().to_string()).collect()
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Body {
    group_name: Option<String>,
    group_id: Option<String>,
    playlist_item_id: Option<String>,
    #[serde(default)]
    playlist_item_ids: Vec<String>,
    #[serde(default)]
    playing_queue: Vec<String>,
    #[serde(default)]
    item_ids: Vec<String>,
    #[serde(default)]
    playing_item_position: usize,
    #[serde(default)]
    start_position_ticks: i64,
    #[serde(default)]
    position_ticks: i64,
    #[serde(default)]
    new_index: usize,
    mode: Option<String>,
    #[serde(default)]
    ignore_wait: bool,
    #[serde(default)]
    clear_playlist: bool,
    #[serde(default)]
    clear_playing_item: bool,
}

/// `POST /sync_play/new`: the new group, as Jellyfin answers it.
pub async fn create(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<Json<GroupInfo>> {
    let session = session(&user, input.request(), true).await?;
    
    let name = input.group_name.as_ref().map(|n| n.trim().to_owned()).unwrap_or_else(|| format!("{}'s group", user.name));
    Ok(Json(syncplay.create(session, &user.name, name)))
}

/// `POST /sync_play/join`
pub async fn join(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = session(&user, input.request(), false).await?;
    
    syncplay.join(session, &user.name, input.group_id.as_deref().and_then(parse_id).or_abort(400)?);
    Ok(NoContent)
}

/// `POST /sync_play/leave`
pub async fn leave(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    syncplay.leave(member(&syncplay, &user, &request).await?);
    Ok(NoContent)
}

/// `GET /sync_play/list`
pub async fn index(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<Json<Vec<GroupInfo>>> {
    session(&user, &request, false).await?;
    Ok(Json(syncplay.list()))
}

/// `GET /sync_play/{id}`
pub async fn show(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<GroupInfo>> {
    session(&user, &request, false).await?;
    Ok(Json(syncplay.find(parse_id(&id).or_abort(404)?).or_abort(404)?))
}

pub async fn pause(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::pause).await
}

pub async fn unpause(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::unpause).await
}

pub async fn stop(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::stop).await
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PingBody {
    ping: Option<i64>,
}

/// `POST /sync_play/ping`: the member's ping sets the delay of the group's next unpause.
pub async fn ping(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<PingBody>) -> laravel::Result<NoContent> {
    let session = session(&user, input.request(), false).await?;
    syncplay.with(session, |g| g.ping(session, input.ping.unwrap_or_default()));
    Ok(NoContent)
}

pub async fn seek(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| g.seek(input.position_ticks));
    Ok(NoContent)
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BufferBody {
    when: Option<String>,
    position_ticks: Option<i64>,
    is_playing: Option<bool>,
    playlist_item_id: Option<String>,
}

/// `POST /sync_play/buffering` and `/ready`: a member loading, or done loading, the current item.
pub async fn buffering(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<BufferBody>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    syncplay.with(session, |g| g.buffering(session, input.playlist_item_id.as_deref()));
    Ok(NoContent)
}

pub async fn ready(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<BufferBody>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    let sent = input.when.as_deref().and_then(|t| t.parse::<laravel::time::Timestamp>().ok()).map(|t| t.as_millisecond());
    let position = input.position_ticks.unwrap_or_default();
    syncplay.with(session, |g| g.ready(session, input.playlist_item_id.as_deref(), sent, position, input.is_playing.unwrap_or_default()));
    Ok(NoContent)
}

pub async fn ignore_wait(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| g.ignore_wait(session, input.ignore_wait));
    Ok(NoContent)
}

/// `POST /sync_play/set_new_queue`
pub async fn set_new_queue(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| g.set_queue(ids(input.playing_queue.clone()), input.playing_item_position, input.start_position_ticks));
    Ok(NoContent)
}

fn index_of(group: &Group, playlist_item_id: Option<&str>) -> Option<usize> {
    group.playlist.iter().position(|e| Some(e.playlist_item_id.as_str()) == playlist_item_id)
}

pub async fn set_playlist_item(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| index_of(g, input.playlist_item_id.as_deref()).map(|i| g.go_to(i, true, "SetCurrentItem")));
    Ok(NoContent)
}

/// `POST /sync_play/next_item` and `/previous_item`: only from the item still playing, so two clicks don't skip twice.
async fn step(syncplay: &SyncPlay, user: &User, input: ValidRequest<Body>, forward: bool) -> laravel::Result<NoContent> {
    let session = member(syncplay, user, input.request()).await?;
    syncplay.with(session, |g| {
        if g.index.is_none() || index_of(g, input.playlist_item_id.as_deref()) != g.index { return }
        if let Some(to) = g.neighbour(forward) { g.go_to(to, true, if forward { "NextItem" } else { "PreviousItem" }) }
    });
    Ok(NoContent)
}

pub async fn next_item(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    step(&syncplay, &user, input, true).await
}

pub async fn previous_item(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    step(&syncplay, &user, input, false).await
}

pub async fn remove(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| {
        let playing = g.current().cloned();
        g.playlist.retain(|e| {
            let is_playing = Some(e) == playing.as_ref();
            let cleared = if is_playing { input.clear_playing_item } else { input.clear_playlist };
            !cleared && !input.playlist_item_ids.contains(&e.playlist_item_id)
        });
        g.reindex(playing, "RemoveItems");
    });
    Ok(NoContent)
}

pub async fn move_item(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| {
        let Some(from) = index_of(g, input.playlist_item_id.as_deref()) else { return };
        let playing = g.current().cloned();
        let moved = g.playlist.remove(from);
        g.playlist.insert(input.new_index.min(g.playlist.len()), moved);
        g.reindex(playing, "MoveItem");
    });
    Ok(NoContent)
}

/// `POST /sync_play/queue`: at the end, or right after the playing item with `QueueNext`.
pub async fn queue(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    syncplay.with(session, |g| {
        let next = input.mode.as_deref() == Some("QueueNext");
        let entries: Vec<Entry> = ids(input.item_ids.clone()).into_iter().map(Entry::new).collect();
        let at = if next { g.index.map_or(g.playlist.len(), |i| i + 1) } else { g.playlist.len() };
        g.playlist.splice(at..at, entries);
        if g.index.is_none() && !g.playlist.is_empty() {
            g.index = Some(0);
        }
        g.queue_changed(if next { "QueueNext" } else { "Queue" });
    });
    Ok(NoContent)
}

pub async fn repeat_mode(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    let mode = input.mode.clone().filter(|m| ["RepeatOne", "RepeatAll", "RepeatNone"].contains(&m.as_str())).or_abort(400)?;
    syncplay.with(session, |g| {
        g.repeat = mode;
        g.queue_changed("RepeatMode");
    });
    Ok(NoContent)
}

pub async fn shuffle_mode(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    
    let shuffle = input.mode.as_deref().filter(|m| ["Shuffle", "Sorted"].contains(m)).or_abort(400)? == "Shuffle";
    syncplay.with(session, |g| g.set_shuffle(shuffle));
    Ok(NoContent)
}
