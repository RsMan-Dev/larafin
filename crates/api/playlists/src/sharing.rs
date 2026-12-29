//! Who a playlist is shared with: its users, and each user's share, its edit right, or its removal.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_db::{PlaylistUser, User};
use larafin_ids::parse_id;
use larafin_json::Json;

use crate::access::{editable, grant, owned, readable, set_share};
use crate::requests::EditInput;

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
