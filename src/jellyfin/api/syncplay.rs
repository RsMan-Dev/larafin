//! `/sync_play/*`: each request acts on the caller's session group; the answer goes out on the sockets.

use laravel::prelude::*;
use serde_json::Value;

use crate::jellyfin::auth;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, parse_id};
use crate::jellyfin::syncplay::{self, Entry, Group};
use crate::models::User;

/// The caller's session, if its policy lets it use SyncPlay; `create` asks for the right to make groups.
async fn session(user: &User, request: &Request, create: bool) -> laravel::Result<i64> {
    let access = resources::policy(user)["sync_play_access"].as_str().unwrap_or("None").to_owned();
    if access == "None" || (create && access != "CreateAndJoinGroups") {
        return Err(laravel::abort(403));
    }
    Ok(auth::device(request).await?.id)
}

/// Applies `change` to the caller's group.
async fn act(user: &User, request: &Request, change: impl FnOnce(&mut Group)) -> laravel::Result<StatusCode> {
    syncplay::with(session(user, request, false).await?, change);
    Ok(StatusCode::NO_CONTENT)
}

fn ids(list: Vec<String>) -> Vec<String> {
    list.iter().filter_map(|i| parse_id(i)).map(|i| i.simple().to_string()).collect()
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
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
    playing_item_position: Option<usize>,
    start_position_ticks: Option<i64>,
    position_ticks: Option<i64>,
    new_index: Option<usize>,
    mode: Option<String>,
    ignore_wait: Option<bool>,
    #[serde(default)]
    clear_playlist: bool,
    #[serde(default)]
    clear_playing_item: bool,
}

/// `POST /sync_play/new`
pub async fn create(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, true).await?;
    let body: Body = request.parse()?;
    syncplay::create(session, &user.name, body.group_name.unwrap_or_else(|| format!("{}'s group", user.name)));
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/join`
pub async fn join(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::join(session, &user.name, body.group_id.as_deref().and_then(parse_id).or_abort(400)?);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/leave`
pub async fn leave(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    syncplay::leave(session(&user, &request, false).await?);
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /sync_play/list`
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    session(&user, &request, false).await?;
    Ok(Json(Pascal(syncplay::list())))
}

/// `GET /sync_play/{id}`
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    session(&user, &request, false).await?;
    Ok(Json(Pascal(syncplay::find(parse_id(&id).or_abort(404)?).or_abort(404)?)))
}

pub async fn pause(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    act(&user, &request, Group::pause).await
}

pub async fn unpause(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    act(&user, &request, Group::unpause).await
}

pub async fn stop(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    act(&user, &request, Group::stop).await
}

/// `POST /sync_play/ping`: the delay is fixed, so the round trip is not kept.
pub async fn ping(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    session(&user, &request, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn seek(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| g.seek(body.position_ticks.unwrap_or(0)));
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/buffering` and `/ready`: a member loading, or done loading, the current item.
pub async fn buffering(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    syncplay::with(session, |g| g.buffering(session));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn ready(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    syncplay::with(session, |g| g.ready(session));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn ignore_wait(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| g.ignore_wait(session, body.ignore_wait.unwrap_or(false)));
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/set_new_queue`
pub async fn set_new_queue(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| g.set_queue(ids(body.playing_queue), body.playing_item_position.unwrap_or(0), body.start_position_ticks.unwrap_or(0)));
    Ok(StatusCode::NO_CONTENT)
}

fn index_of(group: &Group, playlist_item_id: Option<&str>) -> Option<usize> {
    group.playlist.iter().position(|e| Some(e.playlist_item_id.as_str()) == playlist_item_id)
}

pub async fn set_playlist_item(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| index_of(g, body.playlist_item_id.as_deref()).map(|i| g.go_to(i, "SetCurrentItem")));
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/next_item` and `/previous_item`: only from the item still playing, so two clicks don't skip twice.
async fn step(user: &User, request: Request, forward: bool) -> laravel::Result<StatusCode> {
    let session = session(user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| {
        let (Some(at), len) = (g.index.filter(|i| index_of(g, body.playlist_item_id.as_deref()) == Some(*i)), g.playlist.len()) else { return };
        let wrap = g.repeat == "RepeatAll";
        let to = match forward {
            true if at + 1 < len => Some(at + 1),
            true => wrap.then_some(0),
            false if at > 0 => Some(at - 1),
            false => wrap.then_some(len - 1),
        };
        to.map(|to| g.go_to(to, if forward { "NextItem" } else { "PreviousItem" }));
    });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn next_item(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    step(&user, request, true).await
}

pub async fn previous_item(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    step(&user, request, false).await
}

pub async fn remove(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| {
        let playing = g.current().cloned();
        g.playlist.retain(|e| {
            let is_playing = Some(e) == playing.as_ref();
            let cleared = if is_playing { body.clear_playing_item } else { body.clear_playlist };
            !cleared && !body.playlist_item_ids.contains(&e.playlist_item_id)
        });
        g.reindex(playing, "RemoveItems");
    });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_item(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| {
        let Some(from) = index_of(g, body.playlist_item_id.as_deref()) else { return };
        let playing = g.current().cloned();
        let moved = g.playlist.remove(from);
        g.playlist.insert(body.new_index.unwrap_or(0).min(g.playlist.len()), moved);
        g.reindex(playing, "MoveItem");
    });
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sync_play/queue`: at the end, or right after the playing item with `QueueNext`.
pub async fn queue(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| {
        let next = body.mode.as_deref() == Some("QueueNext");
        let entries: Vec<Entry> = ids(body.item_ids).into_iter().map(Entry::new).collect();
        let at = if next { g.index.map_or(g.playlist.len(), |i| i + 1) } else { g.playlist.len() };
        g.playlist.splice(at..at, entries);
        if g.index.is_none() && !g.playlist.is_empty() {
            g.index = Some(0);
        }
        g.queue_changed(if next { "QueueNext" } else { "Queue" });
    });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn repeat_mode(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    let mode = body.mode.filter(|m| ["RepeatOne", "RepeatAll", "RepeatNone"].contains(&m.as_str())).or_abort(400)?;
    syncplay::with(session, |g| {
        g.repeat = mode;
        g.queue_changed("RepeatMode");
    });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn shuffle_mode(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    let session = session(&user, &request, false).await?;
    let body: Body = request.parse()?;
    syncplay::with(session, |g| g.set_shuffle(body.mode.as_deref() == Some("Shuffle")));
    Ok(StatusCode::NO_CONTENT)
}
