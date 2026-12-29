use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, User};
use larafin_extensions::EventKind;
use larafin_item_resources::UserDataResource;
use larafin_json::Json;

use crate::answer::changed;
use crate::lookup::{find_item, user_item};
use crate::played::follow;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct UserDataInput {
    is_favorite: Option<bool>,
    played: Option<bool>,
    playback_position_ticks: Option<i64>,
    play_count: Option<i32>,
    likes: Option<bool>,
    rating: Option<f64>,
    last_played_date: Option<String>,
}

/// `POST /user_items/{id}/user_data`: applies the fields sent; ticks are stored as whole seconds.
pub async fn update_data(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Valid(input): Valid<UserDataInput>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::edit_preferences, ()).await?;
    let item = find_item(&id, &user).await?;
    let mut row = user_item(&user, item.id).await?;
    if let Some(rating) = input.rating {
        if !(0.0..=10.0).contains(&rating) {
            return Err(laravel::abort(400));
        }
        update!(row { rating: Some(rating), likes: Some(rating >= 6.5) }).await?;
    }
    let mut update = row.update();
    if let Some(on) = input.is_favorite {
        update = update.is_favorite(on);
    }
    if let Some(played) = input.played {
        update = update.played(played);
    }
    if let Some(ticks) = input.playback_position_ticks {
        update = update.position_ms(larafin_item_resources::ms(ticks).max(0));
    }
    if let Some(count) = input.play_count {
        update = update.play_count(count);
    }
    // As Jellyfin's UserItemData.Likes: a thumb is a rating of 10 or 1, unless a rating is given too.
    if let Some(likes) = input.likes.filter(|_| input.rating.is_none()) {
        update = update.likes(Some(likes)).rating(Some(if likes { 10.0 } else { 1.0 }));
    }
    if let Some(date) = input.last_played_date {
        let at: laravel::time::Timestamp = date.parse().or_else(|_| format!("{date}Z").parse()).map_err(|_| laravel::abort(400))?;
        update = update.last_played_at(Some(at));
    }
    update.await?;
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserData");
    follow(&user, &item).await?;
    changed(&user, &user_item(&user, item.id).await?, &item).await
}

pub async fn update_data_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>, Valid(input): Valid<UserDataInput>) -> laravel::Result<Json<UserDataResource>> {
    update_data(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id), Valid(input)).await
}
