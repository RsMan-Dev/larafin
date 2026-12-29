use laravel::db::{self, col};
use laravel::model::{create, update};
use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{NameFavorite, User};
use larafin_extensions::EventKind;
use larafin_ids::parse_id;
use larafin_item_resources::UserDataResource;
use larafin_json::Json;
use larafin_names::{name_key, name_user_data};
use larafin_sockets::Sockets;

use crate::answer::{announce, changed};
use crate::lookup::{named, user_item, visible_item};

/// Marks or unmarks a person, genre or studio: their favorite is a `name_favorites` row, not one of `user_item`.
async fn set_name_favorite(user: &User, id: &str, on: bool) -> laravel::Result<Json<UserDataResource>> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let (kind, name) = named(id).await?.or_abort(404)?;
    let name_id = parse_id(id).or_abort(404)?.simple().to_string();
    if on {
        let key = name_key(kind, &name);
        NameFavorite::first_or_create(NameFavorite::user_id.eq(user.id) & NameFavorite::name_id.eq(name_id.clone()), create!(NameFavorite { user_id: user.id, name_id: name_id.clone(), data_key: key, .. })).await?;
    } else {
        db::table("name_favorites").filter(col("user_id").eq(user.id) & col("name_id").eq(name_id.clone())).delete().await?;
    }
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), parse_id(id), "UpdateUserData");
    Ok(announce(&sockets, user, name_user_data(kind, &name, &name_id, on)))
}

async fn set_favorite(user: &User, id: &str, on: bool) -> laravel::Result<Json<UserDataResource>> {
    let Some(item) = visible_item(id, user).await? else { return set_name_favorite(user, id, on).await };
    let mut row = user_item(user, item.id).await?;
    update!(row { is_favorite: on }).await?;
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserData");
    changed(user, &row, &item).await
}

/// `POST /user_favorite_items/{id}`
pub async fn favorite(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    set_favorite(&user, &id, true).await
}

/// `DELETE /user_favorite_items/{id}`
pub async fn unfavorite(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    set_favorite(&user, &id, false).await
}

pub async fn favorite_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    favorite(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id)).await
}

pub async fn unfavorite_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unfavorite(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id)).await
}
