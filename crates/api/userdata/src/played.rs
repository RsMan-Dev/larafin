use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_accounts::UserChoice;
use larafin_db::{Item, SeriesProgress, User, UserItem};
use larafin_extensions::EventKind;
use larafin_item_resources::UserDataResource;
use larafin_json::Json;
use larafin_sessions::session_users;

use crate::answer::changed;
use crate::lookup::{find_item, user_item};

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
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item_id), "TogglePlayed");
    Ok(row)
}

/// Moves the user's cursor in the show of an episode, a season or a series.
pub(crate) async fn follow(user: &User, item: &Item) -> laravel::Result<()> {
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
    let user = larafin_accounts::target(&me, Some(&user_id)).await?;
    played_by(&user, &id, date_played(&dated)?, &request).await
}

pub async fn unplayed_for_user(Authenticated(me): Authenticated<User>, Params((user_id, id)): Params<(String, String)>) -> laravel::Result<Json<UserDataResource>> {
    unplayed(Authenticated(larafin_accounts::target(&me, Some(&user_id)).await?), Query(larafin_accounts::UserChoice::default()), Params(id)).await
}
