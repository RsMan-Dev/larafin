use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, UserDataResource, parse_id};
use crate::jellyfin::socket;
use crate::models::{Item, User, UserItem};

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct UserDataInput {
    is_favorite: Option<bool>,
    played: Option<bool>,
    playback_position_ticks: Option<i64>,
}

/// The item at `id`, or 404.
async fn find_item(id: &str) -> laravel::Result<Item> {
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

/// The user's row for the item, created when it is missing.
async fn user_item(user: &User, item_id: Uuid) -> laravel::Result<UserItem> {
    UserItem::first_or_create(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item_id), create!(UserItem { user_id: user.id, item_id, .. })).await
}

fn respond(row: &UserItem, item: &Item) -> Json<Pascal<Value>> {
    Json(Pascal(json!(UserDataResource::new(Some(row), item))))
}

/// Answers a change, and tells the user's other open clients about it.
fn changed(user: &User, row: &UserItem, item: &Item) -> Json<Pascal<Value>> {
    let mut data = json!(UserDataResource::new(Some(row), item));
    data["item_id"] = json!(item.id.simple().to_string());
    socket::send_to_user(user.id, "UserDataChanged", json!({ "user_id": user.id.simple().to_string(), "user_data_list": [data] }));
    respond(row, item)
}

async fn set_favorite(user: &User, id: &str, on: bool) -> laravel::Result<Json<Pascal<Value>>> {
    let item = find_item(id).await?;
    let mut row = user_item(user, item.id).await?;
    update!(row { is_favorite: on }).await?;
    Ok(changed(&user, &row, &item))
}

async fn set_played(user: &User, id: &str, on: bool) -> laravel::Result<Json<Pascal<Value>>> {
    let item = find_item(id).await?;
    let mut row = user_item(user, item.id).await?;
    if on {
        update!(row { played: true, play_count += 1, position_seconds: 0, last_played_at: laravel::now() }).await?;
    } else {
        update!(row { played: false, position_seconds: 0 }).await?;
    }
    Ok(changed(&user, &row, &item))
}

#[laravel::query]
pub struct Rating {
    likes: bool,
}

/// `POST /user_items/{id}/rating?likes=`
pub async fn rate(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(rating): Query<Rating>) -> laravel::Result<Json<Pascal<Value>>> {
    let item = find_item(&id).await?;
    let mut row = user_item(&user, item.id).await?;
    update!(row { likes: Some(rating.likes) }).await?;
    Ok(changed(&user, &row, &item))
}

/// `DELETE /user_items/{id}/rating`
pub async fn unrate(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    let item = find_item(&id).await?;
    let mut row = user_item(&user, item.id).await?;
    update!(row { likes: None }).await?;
    Ok(changed(&user, &row, &item))
}

/// `POST /user_favorite_items/{id}`
pub async fn favorite(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    set_favorite(&user, &id, true).await
}

/// `DELETE /user_favorite_items/{id}`
pub async fn unfavorite(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    set_favorite(&user, &id, false).await
}

pub async fn favorite_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Json<Pascal<Value>>> {
    favorite(user, Params(id)).await
}

pub async fn unfavorite_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Json<Pascal<Value>>> {
    unfavorite(user, Params(id)).await
}

/// `POST /user_played_items/{id}`: one more play, back to the start.
pub async fn played(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    set_played(&user, &id, true).await
}

/// `DELETE /user_played_items/{id}`
pub async fn unplayed(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    set_played(&user, &id, false).await
}

pub async fn played_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Json<Pascal<Value>>> {
    played(user, Params(id)).await
}

pub async fn unplayed_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Json<Pascal<Value>>> {
    unplayed(user, Params(id)).await
}

/// `GET /user_items/{id}/user_data`
pub async fn show_data(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    let item = find_item(&id).await?;
    Ok(respond(&user_item(&user, item.id).await?, &item))
}

pub async fn show_data_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Json<Pascal<Value>>> {
    show_data(user, Params(id)).await
}

/// `POST /user_items/{id}/user_data`: applies the fields sent; ticks are stored as whole seconds.
pub async fn update_data(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    let input: UserDataInput = request.parse()?;
    let item = find_item(&id).await?;
    let mut row = user_item(&user, item.id).await?;
    let mut update = row.update();
    if let Some(on) = input.is_favorite {
        update = update.is_favorite(on);
    }
    if let Some(played) = input.played {
        update = update.played(played);
    }
    if let Some(ticks) = input.playback_position_ticks {
        update = update.position_seconds((ticks / resources::TICKS).clamp(0, i64::from(i32::MAX)) as i32);
    }
    update.await?;
    Ok(changed(&user, &user_item(&user, item.id).await?, &item))
}

pub async fn update_data_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    update_data(user, Params(id), request).await
}
