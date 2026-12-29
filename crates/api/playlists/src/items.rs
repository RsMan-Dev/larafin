//! The items of a playlist: reading them in order, adding, expanding, removing and moving them, and the playlists an item is in.

use std::collections::HashMap;

use laravel::db;
use laravel::http::NoContent;
use laravel::model::{row, update};
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::target;
use larafin_db::PlaylistUser;
use larafin_db::{Item, PlaylistEntry, User};
use larafin_ids::{csv_ids, parse_id};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::access::{editable, readable};
use crate::contents::playable_contents;
use crate::entries::{append, ordered, shown, store_order};
use crate::requests::{EntryQuery, PageQuery, PlaylistQuery};
use crate::responses::EntryResource;

/// `GET /playlists/{id}/items`: one page of entries in order, each with its PlaylistItemId.
pub async fn entries(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Query(page): Query<PageQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<EntryResource>>> {
    let user = target(&me, page.user_id.as_deref()).await?;
    let list = readable(&user, &id).await?;
    let base = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & shown(&user).await?);
    let counted = base.clone();
    let start_index = page.start_index;
    let sorted = base.order_by(PlaylistEntry::position);
    let entries = match page.limit {
        Some(limit) => sorted.offset(start_index).limit(limit),
        None => sorted.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = larafin_item_resources::total_for(&shape, &counted, start_index, page.limit, entries.len()).await?;
    let ids: Vec<Uuid> = entries.iter().map(|e| e.item_id).collect();
    let mut found = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&ids)), &shape, &user).get().await?;
    let view = larafin_item_resources::view(&mut found, &user, server_id(), shape).await?;
    let values: HashMap<Uuid, Item> = found.into_iter().map(|v| (v.id, v)).collect();
    let items: Vec<EntryResource> = entries
        .iter()
        .filter_map(|e| Some(EntryResource { item: ItemResource(values.get(&e.item_id)?.clone()), playlist_item_id: e.id.simple().to_string() }))
        .collect();
    Ok(Scoped(view, Page { items, total_record_count, start_index, owner_id: None }))
}

/// `POST /playlists/{id}/items?ids=`: appends at the end; `expandFolders` adds the contents of folders instead.
pub async fn add(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Query(query): Query<PlaylistQuery>) -> laravel::Result<NoContent> {
    let user = target(&me, query.user_id.as_deref()).await?;
    let list = editable(&user, &id).await?;
    let mut ids = csv_ids(&query.ids);
    if query.expand_folders.unwrap_or(false) {
        ids = playable_contents(&user, ids).await?;
    }
    append(&user, &list, ids, query.position).await?;
    Ok(NoContent)
}

/// `POST /playlists/{id}/items/{entry_id}/expand`: the entry becomes its contents, in place; nothing changes without any.
pub async fn expand(Authenticated(me): Authenticated<User>, Params((id, entry_id)): Params<(String, String)>, Query(query): Query<EntryQuery>) -> laravel::Result<NoContent> {
    let user = target(&me, query.user_id.as_deref()).await?;
    let list = editable(&user, &id).await?;
    let entry_id = parse_id(&entry_id).or_abort(404)?;
    let entries = ordered(&list).await?;
    let entry = entries.iter().find(|e| e.id == entry_id).or_abort(404)?;
    let (at, item) = (entry.position, entry.item_id);
    let contents = playable_contents(&user, vec![item]).await?;
    if contents.is_empty() || contents == [item] {
        return Ok(NoContent);
    }
    let n = contents.len() as i32;
    db::transaction(async |_| {
        PlaylistEntry::query().filter(PlaylistEntry::id.eq(entry_id)).delete().await?;
        PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::position.ge(at + 1)).increment(PlaylistEntry::position, n - 1).await?;
        let rows = contents.iter().enumerate().map(|(offset, id)| row!(PlaylistEntry { playlist_id: list.id, item_id: *id, position: at + offset as i32 }));
        PlaylistEntry::insert(rows).await?;
        Item::refresh_members(vec![list.id]).await?;
        Item::reindex_after_commit(contents.iter().copied().chain([item]).collect()).await?;
        Ok(())
    })
    .await?;
    Ok(NoContent)
}

/// `DELETE /playlists/{id}/items?entry_ids=`: the remaining entries are renumbered.
pub async fn remove(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Query(query): Query<EntryQuery>) -> laravel::Result<NoContent> {
    let user = target(&me, query.user_id.as_deref()).await?;
    let list = editable(&user, &id).await?;
    let gone = csv_ids(&query.entry_ids);
    let items = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::id.is_in(&gone)).pluck(PlaylistEntry::item_id).await?;
    PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::id.is_in(&gone)).delete().await?;
    Item::refresh_members(vec![list.id]).await?;
    Item::reindex_after_commit(items).await?;
    store_order(ordered(&list).await?).await?;
    Ok(NoContent)
}

/// `POST /playlists/{id}/items/{entry_id}/move/{index}`: the entry lands at `index`, counted from 0.
pub async fn move_item(Authenticated(user): Authenticated<User>, Params((id, entry_id, index)): Params<(String, String, usize)>) -> laravel::Result<NoContent> {
    let list = editable(&user, &id).await?;
    let entry_id = parse_id(&entry_id).or_abort(404)?;
    let mut entries = ordered(&list).await?;
    let from = entries.iter().position(|e| e.id == entry_id).or_abort(404)?;
    let to = index.min(entries.len() - 1);
    let mut entry = entries.remove(from);
    if to != from {
        // The entries between the two places each move one step; the moved entry then takes `to`.
        let ((low, high), delta) = if to < from { ((to, from - 1), 1) } else { ((from + 1, to), -1) };
        PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::position.between(low as i32, high as i32)).increment(PlaylistEntry::position, delta).await?;
        update!(entry { position: to as i32 }).await?;
    }
    Ok(NoContent)
}

/// `GET /items/{id}/playlists`: the playlists the user may edit that hold the item, by name; one row per entry, each with
/// its PlaylistItemId, so a menu can take the item out of any of them.
pub async fn of_item(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Query(page): Query<PageQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<EntryResource>>> {
    let user = target(&me, page.user_id.as_deref()).await?;
    let id = parse_id(&id).or_abort(404)?;
    let mine = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id) & PlaylistUser::can_edit.eq(true)).select_column(PlaylistUser::playlist_id);
    let entries = PlaylistEntry::query().filter(PlaylistEntry::item_id.eq(id) & PlaylistEntry::playlist_id.is_in(mine)).get().await?;
    let lists: Vec<Uuid> = entries.iter().map(|e| e.playlist_id).collect();
    let mut found = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&lists)).order_by(Item::sort_name.asc()), &shape, &user).get().await?;
    let view = larafin_item_resources::view(&mut found, &user, server_id(), shape).await?;
    let items: Vec<EntryResource> = found
        .iter()
        .flat_map(|list| entries.iter().filter(move |e| e.playlist_id == list.id).map(move |e| EntryResource { item: ItemResource(list.clone()), playlist_item_id: e.id.simple().to_string() }))
        .collect();
    let total_record_count = items.len() as u64;
    Ok(Scoped(view, Page { items, total_record_count, start_index: 0, owner_id: None }))
}
