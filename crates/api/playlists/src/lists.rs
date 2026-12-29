//! Creating, changing and reading a playlist: its name, its sharing, and the items it is given.

use laravel::db;
use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;

use larafin_accounts::target;
use larafin_db::{Item, PlaylistEntry, PlaylistUser, User};
use larafin_ids::{csv_ids, parse_id};
use larafin_json::Json;
use larafin_libraries::Created;

use crate::access::{editable, readable, set_share};
use crate::entries::{append, shown};
use crate::requests::{PlaylistInput, PlaylistQuery};
use crate::responses::PlaylistDetail;

/// `POST /playlists`: the caller owns the new playlist; `Ids`, `Users` and `IsPublic` are optional.
pub async fn store(Authenticated(me): Authenticated<User>, Query(query): Query<PlaylistQuery>, Valid(input): Valid<PlaylistInput>) -> laravel::Result<Json<Created>> {
    let rules = larafin_db::current_sort_rules().await?;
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
    let rules = larafin_db::current_sort_rules().await?;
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
