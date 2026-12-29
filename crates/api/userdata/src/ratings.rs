use laravel::db::{self, col};
use laravel::model::{create, update};
use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Channel, ChannelRating, NameFavorite, User};
use larafin_extensions::EventKind;
use larafin_ids::parse_id;
use larafin_item_resources::UserDataResource;
use larafin_json::Json;
use larafin_sockets::Sockets;

use crate::answer::{announce, changed};
use crate::lookup::{user_item, visible_item};

/// Likes, dislikes or clears (`None`) a channel: its rating is a `channel_ratings` row, not one of `user_item`.
async fn set_channel_rating(user: &User, id: &str, likes: Option<bool>) -> laravel::Result<Json<UserDataResource>> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let channel = Channel::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    let channel_id = channel.id.simple().to_string();
    db::table("channel_ratings").filter(col("user_id").eq(user.id) & col("channel_id").eq(channel_id.clone())).delete().await?;
    if let Some(likes) = likes {
        create!(ChannelRating { user_id: user.id, channel_id: channel_id.clone(), likes, .. }).await?;
    }
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(channel.id), "UpdateUserRating");
    let is_favorite = NameFavorite::query().filter(NameFavorite::user_id.eq(user.id) & NameFavorite::name_id.eq(channel_id.clone())).exists().await?;
    Ok(announce(&sockets, user, UserDataResource { likes, is_favorite, ..UserDataResource::untouched(channel_id, channel.id) }))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RatingQuery {
    likes: bool,
}

/// `POST /user_items/{id}/rating?likes=`
pub async fn rate(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(rating): Query<RatingQuery>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    let Some(item) = visible_item(&id, &user).await? else { return set_channel_rating(&user, &id, Some(rating.likes)).await };
    let mut row = user_item(&user, item.id).await?;
    update!(row { rating: Some(if rating.likes { 10.0 } else { 1.0 }), likes: Some(rating.likes) }).await?;
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserRating");
    changed(&user, &row, &item).await
}

/// `DELETE /user_items/{id}/rating`
pub async fn unrate(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    let Some(item) = visible_item(&id, &user).await? else { return set_channel_rating(&user, &id, None).await };
    let mut row = user_item(&user, item.id).await?;
    update!(row { rating: None, likes: None }).await?;
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserRating");
    changed(&user, &row, &item).await
}

pub async fn rate_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>, Query(rating): Query<RatingQuery>) -> laravel::Result<Json<UserDataResource>> {
    rate(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id), Query(rating)).await
}

pub async fn unrate_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unrate(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id)).await
}
