//! Who may read, edit or own a playlist: the owner's grant, the shares, and open access.

use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Item, PlaylistUser, User};
use larafin_ids::parse_id;

/// The playlist with this id, or 404 when the id is not a playlist.
pub(crate) async fn playlist(id: &str) -> laravel::Result<Item> {
    Item::first_where(Item::id.eq(parse_id(id).or_abort(404)?) & Item::kind.eq("Playlist")).await?.or_abort(404)
}

pub(crate) async fn grant(list: &Item, user: Uuid) -> laravel::Result<Option<PlaylistUser>> {
    PlaylistUser::first_where(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(user)).await
}

/// Owner, shared or open access; anyone else gets 404.
pub(crate) async fn readable(user: &User, id: &str) -> laravel::Result<Item> {
    let list = playlist(id).await?;
    if !list.open_access && grant(&list, user.id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(list)
}

pub(crate) async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    let list = readable(user, id).await?;
    if !grant(&list, user.id).await?.is_some_and(|row| row.can_edit) {
        return Err(laravel::abort(403));
    }
    Ok(list)
}

pub(crate) async fn owned(user: &User, id: &str) -> laravel::Result<Item> {
    let list = readable(user, id).await?;
    if !grant(&list, user.id).await?.is_some_and(|row| row.is_owner) {
        return Err(laravel::abort(403));
    }
    Ok(list)
}

/// Gives a user a share, replacing an earlier one; the owner's row is never changed.
pub(crate) async fn set_share(list: &Item, user: Uuid, can_edit: bool) -> laravel::Result<()> {
    if grant(list, user).await?.is_some_and(|row| row.is_owner) {
        return Ok(());
    }
    User::find(user).await?.or_abort(404)?;
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id) & PlaylistUser::user_id.eq(user)).delete().await?;
    create!(PlaylistUser { playlist_id: list.id, user_id: user, can_edit: can_edit, is_owner: false }).await?;
    Ok(())
}
