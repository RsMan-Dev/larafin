use crate::jellyfin::api::users::UserChoice;
use laravel::validation::Valid;
use laravel::db::{self, col};
use laravel::model::{create, update};
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::extensions::{EventKind, calls};
use crate::jellyfin::api::browse::{all_studio_names, name_key, name_user_data};
use crate::jellyfin::api::items::find_visible;
use crate::jellyfin::api::remote;
use crate::jellyfin::api::listing;
use crate::jellyfin::resources::{self, UserDataResource, key_parent, parse_id};
use larafin_sockets::Sockets;
use crate::models::{Channel, ChannelRating, Genre, Item, NameFavorite, Person, SeriesProgress, User, UserItem};
use crate::policies::AdminPolicy;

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

/// The item at `id` when the user can see it; none for a person, genre or studio, or an unknown id.
async fn visible_item(id: &str, user: &User) -> laravel::Result<Option<Item>> {
    find_visible(parse_id(id).or_abort(404)?, user).await
}

/// The item at `id`, or 404 when missing or outside the user's libraries.
async fn find_item(id: &str, user: &User) -> laravel::Result<Item> {
    visible_item(id, user).await?.or_abort(404)
}

/// The person, genre, Live TV channel or studio at `id` as its kind and name, or none. A studio's id is the hash of its name.
// shortcut: a music genre shares its row with the genre of that name and answers as `Genre-`; split them if a client reads the MusicGenre key.
async fn named(id: &str) -> laravel::Result<Option<(&'static str, String)>> {
    let Some(uuid) = parse_id(id) else { return Ok(None) };
    if let Some(person) = Person::find(uuid).await? {
        return Ok(Some(("Person", person.name)));
    }
    if let Some(genre) = Genre::find(uuid).await? {
        return Ok(Some(("Genre", genre.name)));
    }
    if let Some(channel) = Channel::find(uuid).await? {
        return Ok(Some(("TvChannel", channel.name)));
    }
    Ok(all_studio_names().await?.into_iter().find(|name| resources::studio_id(name) == id).map(|name| ("Studio", name)))
}

/// The user's row for the item, created when it is missing.
async fn user_item(user: &User, item_id: Uuid) -> laravel::Result<UserItem> {
    UserItem::first_or_create(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item_id), create!(UserItem { user_id: user.id, item_id, .. })).await
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct UserDataChanged {
    user_id: String,
    user_data_list: Vec<UserDataResource>,
}

/// Answers a change, and tells the user's other open clients about it.
fn announce(sockets: &Sockets, user: &User, data: UserDataResource) -> Json<UserDataResource> {
    let list = vec![data.clone()];
    sockets.send_to_user(user.id, "UserDataChanged", UserDataChanged { user_id: user.id.simple().to_string(), user_data_list: list });
    Json(data)
}

async fn changed(user: &User, row: &UserItem, item: &Item) -> laravel::Result<Json<UserDataResource>> {
    let sockets = laravel::resolve::<Sockets>().await?;
    Ok(announce(&sockets, user, UserDataResource::new(Some(row), item, key_parent(item).await?.as_ref())))
}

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
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), parse_id(id), "UpdateUserData");
    Ok(announce(&sockets, user, name_user_data(kind, &name, &name_id, on)))
}

/// Likes, dislikes or clears (`None`) a channel: its rating is a `channel_ratings` row, not one of `user_item`.
async fn set_channel_rating(user: &User, id: &str, likes: Option<bool>) -> laravel::Result<Json<UserDataResource>> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let channel = Channel::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    let channel_id = channel.id.simple().to_string();
    db::table("channel_ratings").filter(col("user_id").eq(user.id) & col("channel_id").eq(channel_id.clone())).delete().await?;
    if let Some(likes) = likes {
        create!(ChannelRating { user_id: user.id, channel_id: channel_id.clone(), likes, .. }).await?;
    }
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(channel.id), "UpdateUserRating");
    let is_favorite = NameFavorite::query().filter(NameFavorite::user_id.eq(user.id) & NameFavorite::name_id.eq(channel_id.clone())).exists().await?;
    Ok(announce(&sockets, user, UserDataResource { likes, is_favorite, ..UserDataResource::untouched(channel_id, channel.id) }))
}

async fn set_favorite(user: &User, id: &str, on: bool) -> laravel::Result<Json<UserDataResource>> {
    let Some(item) = visible_item(id, user).await? else { return set_name_favorite(user, id, on).await };
    let mut row = user_item(user, item.id).await?;
    update!(row { is_favorite: on }).await?;
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserData");
    changed(user, &row, &item).await
}

/// Marks the user's row for the item played (at least one play, back to the start) or unplayed.
async fn mark(user: &User, item_id: Uuid, on: bool, played_at: Option<Timestamp>) -> laravel::Result<UserItem> {
    let mut row = user_item(user, item_id).await?;
    if on {
        // Jellyfin's MarkPlayed: a dated play counts once more, and its date replaces the last one.
        let count = (row.play_count + i32::from(played_at.is_some())).max(1);
        update!(row { played: true, play_count: count, position_ms: 0 }).await?;
        if let Some(at) = played_at {
            update!(row { last_played_at: at }).await?;
        } else if row.last_played_at.is_none() {
            update!(row { last_played_at: laravel::now() }).await?;
        }
    } else {
        // Like Jellyfin's MarkUnplayed, the play is forgotten, so it no longer places the show's cursor.
        update!(row { played: false, play_count: 0, position_ms: 0, last_played_at: None }).await?;
    }
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item_id), "TogglePlayed");
    Ok(row)
}

/// Moves the user's cursor in the show of an episode, a season or a series.
async fn follow(user: &User, item: &Item) -> laravel::Result<()> {
    match (item.kind.as_str(), item.series_id) {
        ("Series", _) => SeriesProgress::sync(user.id, item.id).await?,
        (_, Some(series)) => SeriesProgress::sync(user.id, series).await?,
        _ => {}
    }
    Ok(())
}

async fn set_played(user: &User, id: &str, on: bool) -> laravel::Result<Json<UserDataResource>> {
    let item = find_item(id, user).await?;
    let row = apply_played(user, &item, on, None).await?;
    changed(user, &row, &item).await
}

/// Marks the item and, for a folder, the episodes it holds; the user's show cursor follows.
async fn apply_played(user: &User, item: &Item, on: bool, played_at: Option<Timestamp>) -> laravel::Result<UserItem> {
    let row = mark(user, item.id, on, played_at).await?;
    // Like Jellyfin's MarkPlayed on a folder, the episodes it holds follow.
    let episodes = match item.kind.as_str() {
        "Series" => Item::query().filter(Item::series_id.eq(item.id) & Item::kind.eq("Episode")).get().await?,
        "Season" => Item::query().filter(Item::parent_id.eq(item.id) & Item::kind.eq("Episode")).get().await?,
        _ => Vec::new(),
    };
    for episode in &episodes {
        mark(user, episode.id, on, played_at).await?;
    }
    follow(user, item).await?;
    Ok(row)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayedQuery {
    date_played: Option<String>,
}

/// `datePlayed` as Jellyfin reads it: a zoneless value is UTC, an unreadable one is a bad request.
fn date_played(query: &PlayedQuery) -> laravel::Result<Option<Timestamp>> {
    query.date_played.as_deref().map(|t| t.parse::<Timestamp>().or_else(|_| format!("{t}Z").parse::<Timestamp>())).transpose().map_err(|_| laravel::abort(400))
}

/// The users added to the caller's session (`AdditionalUsers`), as ids.
pub(crate) async fn session_users(request: &Request) -> laravel::Result<Vec<Uuid>> {
    let session = crate::jellyfin::auth::session(request).await?.id;
    let users: Vec<remote::SessionUser> = laravel::cache::get(&remote::key(session, "users")).await?.unwrap_or_default();
    Ok(users.iter().filter_map(|u| parse_id(&u.user_id)).collect())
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
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserRating");
    changed(&user, &row, &item).await
}

/// `DELETE /user_items/{id}/rating`
pub async fn unrate(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    let Some(item) = visible_item(&id, &user).await? else { return set_channel_rating(&user, &id, None).await };
    let mut row = user_item(&user, item.id).await?;
    update!(row { rating: None, likes: None }).await?;
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserRating");
    changed(&user, &row, &item).await
}

pub async fn rate_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>, Query(rating): Query<RatingQuery>) -> laravel::Result<Json<UserDataResource>> {
    rate(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id), Query(rating)).await
}

pub async fn unrate_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unrate(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id)).await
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
    favorite(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id)).await
}

pub async fn unfavorite_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unfavorite(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id)).await
}

/// `POST /user_played_items/{id}?datePlayed=`: one more play, back to the start; the session's additional users too.
pub async fn played(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(dated): Query<PlayedQuery>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    played_by(&user, &id, date_played(&dated)?, &request).await
}

async fn played_by(user: &User, id: &str, played_at: Option<Timestamp>, request: &Request) -> laravel::Result<Json<UserDataResource>> {
    let item = find_item(id, user).await?;
    let row = apply_played(user, &item, true, played_at).await?;
    for other in session_users(request).await? {
        apply_played(&User::find(other).await?.or_abort(404)?, &item, true, played_at).await?;
    }
    changed(user, &row, &item).await
}

/// `DELETE /user_played_items/{id}`
pub async fn unplayed(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<UserDataResource>> {
    let user = choice.user(me).await?;
    set_played(&user, &id, false).await
}

pub async fn played_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>, Query(dated): Query<PlayedQuery>, request: Request) -> laravel::Result<Json<UserDataResource>> {
    let user = super::users::target(&me, Some(&user_id)).await?;
    played_by(&user, &id, date_played(&dated)?, &request).await
}

pub async fn unplayed_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unplayed(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id)).await
}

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
    listing::folder_data(&mut data, &item, &user).await?;
    Ok(Json(data))
}

pub async fn show_data_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    show_data(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id)).await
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
        update = update.position_ms(resources::ms(ticks).max(0));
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
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "UpdateUserData");
    follow(&user, &item).await?;
    changed(&user, &user_item(&user, item.id).await?, &item).await
}

pub async fn update_data_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>, Valid(input): Valid<UserDataInput>) -> laravel::Result<Json<UserDataResource>> {
    update_data(Authenticated(super::users::target(&me, Some(&user_id)).await?), Query(super::users::UserChoice::default()), Params(id), Valid(input)).await
}
