use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, NameFavorite, User, UserItem};
use larafin_ids::parse_id;
use larafin_item_resources::{UserDataResource, key_parent};
use larafin_json::Json;
use larafin_names::name_user_data;

use crate::lookup::{named, visible_item};

/// The user data of a person, genre or studio: its favorite, from `name_favorites`.
async fn name_data(user: &User, id: &str) -> laravel::Result<Json<UserDataResource>> {
    let (kind, name) = named(id).await?.or_abort(404)?;
    let name_id = parse_id(id).or_abort(404)?.simple().to_string();
    let favorite = NameFavorite::query().filter(NameFavorite::user_id.eq(user.id) & NameFavorite::name_id.eq(name_id.clone())).exists().await?;
    Ok(Json(name_user_data(kind, &name, &name_id, favorite)))
}

/// `GET /user_items/{id}/user_data`
pub async fn show_data(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    // As Jellyfin's AssertCanUpdateUser with restrictUserPreferences: an admin, or a user allowed to edit preferences.
    user.authorize(AdminPolicy::edit_preferences, ()).await?;
    let Some(item) = visible_item(&id, &user).await? else { return name_data(&user, &id).await };
    // As Jellyfin, reading data of an item never played answers the defaults without storing a row.
    let row = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item.id)).await?;
    let mut data = UserDataResource::new(row.as_ref(), &item, key_parent(&item).await?.as_ref());
    larafin_item_resources::folder_data(&mut data, &item, &user).await?;
    Ok(Json(data))
}

pub async fn show_data_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    show_data(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id)).await
}
