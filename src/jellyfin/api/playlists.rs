use laravel::validation::Valid;
use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, row, update};
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::api::access;
use crate::jellyfin::base_item::extends;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use larafin_settings::server_id;
use crate::jellyfin::api::collections::Created;
use crate::jellyfin::api::edit::descendants;
use crate::jellyfin::api::users::target;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::{csv_ids, parse_id};
use crate::models::{Genre, Item, PlaylistEntry, PlaylistUser, User};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistQuery {
    name: Option<String>,
    #[serde(default)]
    ids: String,
    position: Option<i32>,
    user_id: Option<String>,
    expand_folders: Option<bool>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EntryQuery {
    #[serde(default)]
    entry_ids: String,
    user_id: Option<String>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageQuery {
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
    user_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PlaylistInput {
    name: Option<String>,
    ids: Option<Vec<String>>,
    users: Option<Vec<ShareInput>>,
    is_public: Option<bool>,
    user_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ShareInput {
    user_id: String,
    can_edit: bool,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct EditInput {
    /// Optional in Jellyfin: an empty body gives read access.
    #[serde(default)]
    can_edit: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PlaylistDetail {
    open_access: bool,
    shares: Vec<PlaylistUser>,
    item_ids: Vec<String>,
}

/// An item with the id of its entry in the playlist.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct EntryResource {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<ItemResource>")]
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

/// Inserts items in order at `position` (the end when absent, the head below 0), skipping ids that are not items the
/// user may see; duplicates are kept.
async fn append(user: &User, list: &Item, ids: Vec<Uuid>, position: Option<i32>) -> laravel::Result<()> {
    let known: Vec<Uuid> = Item::query().filter(Item::id.is_in(&ids) & access::visible(user).await?).pluck(Item::id).await?;
    let ids: Vec<Uuid> = ids.into_iter().filter(|id| known.contains(id)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    // Two additions at once would otherwise read the same length and share positions.
    db::transaction(async |_| {
        let len = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).count().await? as i32;
        let at = position.map_or(len, |p| p.clamp(0, len));
        PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::position.ge(at)).increment(PlaylistEntry::position, ids.len() as i32).await?;
        let rows = ids.iter().enumerate().map(|(offset, id)| row!(PlaylistEntry { playlist_id: list.id, item_id: *id, position: at + offset as i32 }));
        PlaylistEntry::insert(rows).await?;
        Item::refresh_members(vec![list.id]).await?;
        Item::reindex_after_commit(ids).await?;
        Ok(())
    })
    .await
}

/// `POST /playlists`: the caller owns the new playlist; `Ids`, `Users` and `IsPublic` are optional.
pub async fn store(Authenticated(me): Authenticated<User>, Query(query): Query<PlaylistQuery>, Valid(input): Valid<PlaylistInput>) -> laravel::Result<Json<Created>> {
    let rules = crate::models::current_sort_rules().await?;
    let user = target(&me, input.user_id.as_deref().or(query.user_id.as_deref())).await?;
    let name = input.name.or(query.name).filter(|n| !n.trim().is_empty()).or_abort(400)?;
    let list = create!(Item { kind: "Playlist", sort_name: rules.key(&name), name: name, open_access: input.is_public.unwrap_or(false) }).await?;
    create!(PlaylistUser { playlist_id: list.id, user_id: user.id, can_edit: true, is_owner: true }).await?;
    for share in input.users.unwrap_or_default() {
        set_share(&list, parse_id(&share.user_id).or_abort(404)?, share.can_edit).await?;
    }
    let ids: Vec<Uuid> = if query.ids.is_empty() { input.ids.unwrap_or_default().iter().map(String::as_str).filter_map(parse_id).collect() } else { csv_ids(&query.ids) };
    append(&user, &list, ids, None).await?;
    Ok(Json(Created { id: list.id.simple().to_string() }))
}

/// `POST /playlists/{id}`: `Ids` replaces every entry; sharing needs the owner.
pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Valid(input): Valid<PlaylistInput>) -> laravel::Result<NoContent> {
    let rules = crate::models::current_sort_rules().await?;
    let mut list = editable(&user, &id).await?;
    if let Some(name) = input.name.filter(|n| !n.trim().is_empty()) {
        let sort_name = rules.key(&name);
        update!(list { name: name, sort_name: sort_name }).await?;
    }
    if let Some(public) = input.is_public {
        update!(list { open_access: public }).await?;
    }
    if let Some(ids) = input.ids {
        db::transaction(async |_| {
            let before = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).pluck(PlaylistEntry::item_id).await?;
            PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).delete().await?;
            Item::refresh_members(vec![list.id]).await?;
            Item::reindex_after_commit(before).await?;
            append(&user, &list, ids.iter().map(String::as_str).filter_map(parse_id).collect(), None).await
        })
        .await?;
    }
    if let Some(users) = input.users {
        let mut keep = Vec::new();
        for share in &users {
            keep.push(parse_id(&share.user_id).or_abort(404)?);
        }
        PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::is_owner.eq(false) & PlaylistUser::user_id.is_not_in(&keep)).delete().await?;
        for (share, other) in users.iter().zip(keep) {
            set_share(&list, other, share.can_edit).await?;
        }
    }
    Ok(NoContent)
}

/// Entries whose item the user may see: a playlist shared or open does not open its items' libraries.
async fn shown(user: &User) -> laravel::Result<laravel::db::Condition> {
    Ok(PlaylistEntry::item_id.is_in(Item::query().filter(access::visible(user).await?).select_column(Item::id)))
}

/// `GET /playlists/{id}`: the sharing, and the item ids in order.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<PlaylistDetail>> {
    let list = readable(&user, &id).await?;
    let shares = PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & !PlaylistUser::is_owner.eq(true)).get().await?;
    let item_ids: Vec<String> = PlaylistEntry::query()
        .filter(PlaylistEntry::playlist_id.eq(list.id) & shown(&user).await?)
        .order_by(PlaylistEntry::position)
        .pluck(PlaylistEntry::item_id)
        .await?
        .into_iter()
        .map(|id: Uuid| id.simple().to_string())
        .collect();
    Ok(Json(PlaylistDetail { open_access: list.open_access, shares, item_ids }))
}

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
    let total_record_count = listing::total_for(&shape, &counted, start_index, page.limit, entries.len()).await?;
    let ids: Vec<Uuid> = entries.iter().map(|e| e.item_id).collect();
    let mut found = listing::eager(Item::query().filter(Item::id.is_in(&ids)), &shape, &user).get().await?;
    let view = listing::view(&mut found, &user, server_id(), shape).await?;
    let values: HashMap<Uuid, Item> = found.into_iter().map(|v| (v.id, v)).collect();
    let items: Vec<EntryResource> = entries
        .iter()
        .filter_map(|e| Some(EntryResource { item: ItemResource(values.get(&e.item_id)?.clone()), playlist_item_id: e.id.simple().to_string() }))
        .collect();
    Ok(Scoped(view, Page { items, total_record_count, start_index, owner_id: None }))
}

/// Tracks in Jellyfin's album order: album artist, album, then sort name.
async fn by_album(tracks: Vec<Item>) -> laravel::Result<Vec<Item>> {
    let albums: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(tracks.iter().filter_map(|t| t.parent_id).collect::<Vec<_>>())).get().await?.into_iter().map(|a| (a.id, a)).collect();
    let key = |t: &Item| {
        let album = t.parent_id.and_then(|p| albums.get(&p));
        let artist = album.and_then(|a| a.album_artist_list.as_deref().or(a.artists.as_deref()).and_then(|v| v.first()).cloned());
        (artist.unwrap_or_default(), album.map(|a| a.name.clone()).unwrap_or_default(), t.sort_name.clone())
    };
    let mut tracks = tracks;
    tracks.sort_by_cached_key(key);
    Ok(tracks)
}

/// The media a folder plays, in Jellyfin's order, that `user` may see; a folder is never its own content.
async fn folder_contents(user: &User, folder: &Item) -> laravel::Result<Vec<Item>> {
    let visible = access::visible(user).await?;
    let found: Vec<Item> = match folder.kind.as_str() {
        "MusicArtist" => {
            let tracks = Item::query().filter(Item::kind.eq("Audio") & Item::artists.json_contains(folder.name.as_str()) & visible).get().await?;
            return by_album(tracks).await;
        }
        "MusicGenre" => {
            let tracks = Item::query().filter(Item::kind.eq("Audio") & Item::genres.exists_where(Genre::name.eq(folder.name.as_str())) & visible).get().await?;
            return by_album(tracks).await;
        }
        "BoxSet" => {
            let members: Vec<Uuid> = db::table("collection_item").filter(db::col("collection_id").eq(folder.id)).pluck(db::col("item_id")).await?;
            let mut roots = descendants(members.clone()).await?;
            roots.extend(members);
            Item::query().filter(Item::id.is_in(roots) & visible).get().await?
        }
        _ => Item::query().filter(Item::id.is_in(descendants(vec![folder.id]).await?) & visible).get().await?,
    };
    let mut media: Vec<Item> = found.into_iter().filter(|i| matches!(i.media_type(), "Audio" | "Video")).collect();
    media.sort_by(|a, b| (a.parent_index_number, a.index_number, &a.sort_name, a.id).cmp(&(b.parent_index_number, b.index_number, &b.sort_name, b.id)));
    Ok(media)
}

/// What a playlist takes for these ids, in order: a folder gives its contents, anything else itself; only what `user` sees.
pub async fn playable_contents(user: &User, ids: Vec<Uuid>) -> laravel::Result<Vec<Uuid>> {
    let items: Vec<Item> = Item::query().filter(Item::id.is_in(&ids) & access::visible(user).await?).get().await?;
    let mut out = Vec::new();
    for id in ids {
        let Some(item) = items.iter().find(|i| i.id == id) else { continue };
        if item.leaf() {
            out.push(id);
        } else {
            out.extend(folder_contents(user, item).await?.iter().map(|i| i.id));
        }
    }
    Ok(out)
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

/// `GET /playlists/{id}/users`: the owner only; the owner's own row is left out.
pub async fn users(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<PlaylistUser>>> {
    let list = owned(&user, &id).await?;
    Ok(Json(PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::is_owner.eq(false)).get().await?))
}

/// `GET /playlists/{id}/users/{user_id}`: the owner reads their own row; an editor or the user themself reads any row.
pub async fn user(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>) -> laravel::Result<Json<PlaylistUser>> {
    let list = readable(&user, &id).await?;
    let mine = grant(&list, user.id).await?;
    if mine.as_ref().is_some_and(|row| row.is_owner) {
        return Ok(Json(mine.or_abort(404)?));
    }
    let other = parse_id(&other).or_abort(404)?;
    if !(other == user.id || mine.is_some_and(|row| row.can_edit)) {
        return Err(laravel::abort(403));
    }
    Ok(Json(grant(&list, other).await?.or_abort(404)?))
}

/// `POST /playlists/{id}/users/{user_id}`: shares with a user, or changes their `CanEdit`.
pub async fn share_with(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>, Valid(input): Valid<EditInput>) -> laravel::Result<NoContent> {
    let list = owned(&user, &id).await?;
    let target = parse_id(&other).or_abort(404)?;
    if target == user.id {
        return Err(laravel::abort(403));
    }
    set_share(&list, target, input.can_edit).await?;
    Ok(NoContent)
}

/// `DELETE /playlists/{id}/users/{user_id}`: the owner or an editor; the owner's row stays.
pub async fn unshare(Authenticated(user): Authenticated<User>, Params((id, other)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let list = editable(&user, &id).await?;
    let target = parse_id(&other).or_abort(404)?;
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(target) & PlaylistUser::is_owner.eq(false)).delete().await?;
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
    let mut found = listing::eager(Item::query().filter(Item::id.is_in(&lists)).order_by(Item::sort_name.asc()), &shape, &user).get().await?;
    let view = listing::view(&mut found, &user, server_id(), shape).await?;
    let items: Vec<EntryResource> = found
        .iter()
        .flat_map(|list| entries.iter().filter(move |e| e.playlist_id == list.id).map(move |e| EntryResource { item: ItemResource(list.clone()), playlist_item_id: e.id.simple().to_string() }))
        .collect();
    let total_record_count = items.len() as u64;
    Ok(Scoped(view, Page { items, total_record_count, start_index: 0, owner_id: None }))
}
