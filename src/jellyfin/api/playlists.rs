use std::collections::HashMap;

use laravel::config::Section;
use laravel::model::{create, row, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::browse::Paged;
use crate::jellyfin::api::listing;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::ItemResource;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, PlaylistEntry, PlaylistUser, User};

#[laravel::query]
pub struct PlaylistQuery {
    name: Option<String>,
    ids: Option<String>,
    position: Option<i32>,
}

#[laravel::query]
pub struct EntryQuery {
    entry_ids: Option<String>,
}

#[laravel::query]
pub struct PageQuery {
    start_index: Option<u64>,
    limit: Option<u64>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct PlaylistInput {
    name: Option<String>,
    ids: Option<Vec<String>>,
    users: Option<Vec<ShareInput>>,
    is_public: Option<bool>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct ShareInput {
    user_id: String,
    can_edit: bool,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct EditInput {
    can_edit: bool,
}

fn uuids<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<Uuid> {
    ids.into_iter().filter_map(parse_id).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Share {
    user_id: String,
    can_edit: bool,
}

fn share(row: &PlaylistUser) -> Share {
    Share { user_id: row.user_id.simple().to_string(), can_edit: row.can_edit }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Created {
    id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PlaylistDetail {
    open_access: bool,
    shares: Vec<Share>,
    item_ids: Vec<String>,
}

/// An item resource with the id of its entry in the playlist.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct EntryResource {
    #[serde(flatten)]
    item: ItemResource,
    playlist_item_id: String,
}

/// The playlist with this id, or 404 when the id is not a playlist.
async fn playlist(id: &str) -> laravel::Result<Item> {
    Item::first_where(Item::id.eq(parse_id(id).or_abort(404)?) & Item::kind.eq("Playlist")).await?.or_abort(404)
}

async fn grant(list: &Item, user: Uuid) -> laravel::Result<Option<PlaylistUser>> {
    PlaylistUser::first_where(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(user)).await
}

/// Owner, shared or open access; anyone else gets 404.
async fn readable(user: &User, id: &str) -> laravel::Result<Item> {
    let list = playlist(id).await?;
    if !list.open_access && grant(&list, user.id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(list)
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    let list = readable(user, id).await?;
    if !grant(&list, user.id).await?.is_some_and(|row| row.can_edit) {
        return Err(laravel::abort(403));
    }
    Ok(list)
}

async fn owned(user: &User, id: &str) -> laravel::Result<Item> {
    let list = readable(user, id).await?;
    if !grant(&list, user.id).await?.is_some_and(|row| row.is_owner) {
        return Err(laravel::abort(403));
    }
    Ok(list)
}

/// Gives a user a share, replacing an earlier one; the owner's row is never changed.
async fn set_share(list: &Item, user: Uuid, can_edit: bool) -> laravel::Result<()> {
    if grant(list, user).await?.is_some_and(|row| row.is_owner) {
        return Ok(());
    }
    User::find(user).await?.or_abort(404)?;
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(user)).delete().await?;
    create!(PlaylistUser { playlist_id: list.id, user_id: user, can_edit: can_edit, is_owner: false }).await?;
    Ok(())
}

async fn ordered(list: &Item) -> laravel::Result<Vec<PlaylistEntry>> {
    PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).order_by(PlaylistEntry::position).get().await
}

/// Writes positions 0..n for entries in order, touching only those that changed.
async fn store_order(entries: Vec<PlaylistEntry>) -> laravel::Result<()> {
    for (position, mut entry) in entries.into_iter().enumerate() {
        if entry.position != position as i32 {
            update!(entry { position: position as i32 }).await?;
        }
    }
    Ok(())
}

/// Inserts items in order at `position` (the end when absent, the head below 0), skipping ids that are not items; duplicates are kept.
async fn append(list: &Item, ids: Vec<Uuid>, position: Option<i32>) -> laravel::Result<()> {
    let known: Vec<Uuid> = Item::query().filter(Item::id.is_in(&ids)).pluck(Item::id).await?;
    let ids: Vec<Uuid> = ids.into_iter().filter(|id| known.contains(id)).collect();
    let len = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).count().await? as i32;
    let at = position.map_or(len, |p| p.clamp(0, len));
    for mut entry in PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::position.ge(at)).get().await? {
        let moved = entry.position + ids.len() as i32;
        update!(entry { position: moved }).await?;
    }
    let rows = ids.into_iter().enumerate().map(|(offset, id)| row!(PlaylistEntry { playlist_id: list.id, item_id: id, position: at + offset as i32 }));
    PlaylistEntry::insert(rows).await?;
    Ok(())
}

/// `POST /playlists`: the caller owns the new playlist; `Ids`, `Users` and `IsPublic` are optional.
pub async fn store(Authenticated(user): Authenticated<User>, Query(query): Query<PlaylistQuery>, request: Request) -> laravel::Result<Json<Created>> {
    let input: PlaylistInput = request.parse()?;
    let name = input.name.or(query.name).filter(|n| !n.trim().is_empty()).or_abort(400)?;
    let list = create!(Item { kind: "Playlist", sort_name: Item::sort_key(&name), name: name, open_access: input.is_public.unwrap_or(false) }).await?;
    create!(PlaylistUser { playlist_id: list.id, user_id: user.id, can_edit: true, is_owner: true }).await?;
    for share in input.users.unwrap_or_default() {
        set_share(&list, parse_id(&share.user_id).or_abort(404)?, share.can_edit).await?;
    }
    let ids = uuids(input.ids.unwrap_or_default().iter().map(String::as_str).chain(query.ids.as_deref().unwrap_or_default().split(',')));
    append(&list, ids, None).await?;
    Ok(Json(Created { id: list.id.simple().to_string() }))
}

/// `POST /playlists/{id}`: `Ids` replaces every entry; sharing needs the owner.
pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let input: PlaylistInput = request.parse()?;
    let mut list = match input.users.is_some() {
        true => owned(&user, &id).await?,
        false => editable(&user, &id).await?,
    };
    if let Some(name) = input.name.filter(|n| !n.trim().is_empty()) {
        let sort_name = Item::sort_key(&name);
        update!(list { name: name, sort_name: sort_name }).await?;
    }
    if let Some(public) = input.is_public {
        update!(list { open_access: public }).await?;
    }
    if let Some(ids) = input.ids {
        PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).delete().await?;
        append(&list, uuids(ids.iter().map(String::as_str)), None).await?;
    }
    for share in input.users.unwrap_or_default() {
        set_share(&list, parse_id(&share.user_id).or_abort(404)?, share.can_edit).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /playlists/{id}`: the sharing, and the item ids in order.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<PlaylistDetail>> {
    let list = readable(&user, &id).await?;
    let shares: Vec<Share> = PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & !PlaylistUser::is_owner.eq(true)).get().await?.iter().map(share).collect();
    let item_ids: Vec<String> = PlaylistEntry::query()
        .filter(PlaylistEntry::playlist_id.eq(list.id))
        .order_by(PlaylistEntry::position)
        .pluck(PlaylistEntry::item_id)
        .await?
        .into_iter()
        .map(|id: Uuid| id.simple().to_string())
        .collect();
    Ok(Json(PlaylistDetail { open_access: list.open_access, shares, item_ids }))
}

/// `GET /playlists/{id}/items`: one page of entries in order, each with its PlaylistItemId.
pub async fn entries(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(page): Query<PageQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Paged<EntryResource>>> {
    let list = readable(&user, &id).await?;
    let base = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id));
    let counted = base.clone();
    let start_index = page.start_index.unwrap_or(0);
    let sorted = base.order_by(PlaylistEntry::position);
    let entries = match page.limit {
        Some(limit) => sorted.offset(start_index).limit(limit),
        None => sorted.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, page.limit, entries.len()).await?;
    let ids: Vec<Uuid> = entries.iter().map(|e| e.item_id).collect();
    let mut found = Item::query().filter(Item::id.is_in(&ids)).get().await?;
    let values: HashMap<Uuid, ItemResource> = listing::resources(&mut found, &user, &server.id, &shape).await?.into_iter().map(|v| (v.id, v)).collect();
    let items = entries
        .iter()
        .filter_map(|e| Some(EntryResource { item: values.get(&e.item_id)?.clone(), playlist_item_id: e.id.simple().to_string() }))
        .collect();
    Ok(Json(Paged { items, total_record_count, start_index }))
}

/// `POST /playlists/{id}/items?ids=`: appends at the end.
pub async fn add(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<PlaylistQuery>) -> laravel::Result<StatusCode> {
    let list = editable(&user, &id).await?;
    append(&list, uuids(query.ids.as_deref().unwrap_or_default().split(',')), query.position).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /playlists/{id}/items?entry_ids=`: the remaining entries are renumbered.
pub async fn remove(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<EntryQuery>) -> laravel::Result<StatusCode> {
    let list = editable(&user, &id).await?;
    let gone = uuids(query.entry_ids.as_deref().unwrap_or_default().split(','));
    PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::id.is_in(&gone)).delete().await?;
    store_order(ordered(&list).await?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /playlists/{id}/items/{entry_id}/move/{index}`: the entry lands at `index`, counted from 0.
pub async fn move_item(Authenticated(user): Authenticated<User>, Params((id, entry_id, index)): Params<(String, String, usize)>) -> laravel::Result<StatusCode> {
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
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /playlists/{id}/users`: everyone with a row, the owner included.
pub async fn users(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<Share>>> {
    let list = readable(&user, &id).await?;
    let rows = PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id)).get().await?;
    Ok(Json(rows.iter().map(share).collect()))
}

/// `GET /playlists/{id}/users/{user_id}`
pub async fn user(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>) -> laravel::Result<Json<Share>> {
    let list = readable(&user, &id).await?;
    let row = grant(&list, parse_id(&other).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(share(&row)))
}

/// `POST /playlists/{id}/users/{user_id}`: shares with a user, or changes their `CanEdit`.
pub async fn share_with(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>, request: Request) -> laravel::Result<StatusCode> {
    let input: EditInput = request.parse()?;
    let list = owned(&user, &id).await?;
    let target = parse_id(&other).or_abort(404)?;
    if target == user.id {
        return Err(laravel::abort(403));
    }
    set_share(&list, target, input.can_edit).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /playlists/{id}/users/{user_id}`: the owner cannot be removed.
pub async fn unshare(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    let list = owned(&user, &id).await?;
    let target = parse_id(&other).or_abort(404)?;
    if target == user.id {
        return Err(laravel::abort(403));
    }
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(target)).delete().await?;
    Ok(StatusCode::NO_CONTENT)
}
