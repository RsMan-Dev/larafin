use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_db::User;
use larafin_ids::parse_id;
use larafin_syncplay::{Entry, Group, SyncPlay};

use crate::access::member;
use crate::body::Body;

fn ids(list: Vec<String>) -> Vec<String> {
    list.iter().filter_map(|i| parse_id(i)).map(|i| i.simple().to_string()).collect()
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
