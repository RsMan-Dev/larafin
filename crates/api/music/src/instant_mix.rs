use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Genre, User};
use larafin_ids::parse_id;
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::mix::{mix, of_item};

fn two_hundred() -> u64 {
    200
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixQuery {
    id: Option<String>,
    #[serde(default = "two_hundred")]
    limit: u64,
}

/// `GET /items/{id}/instant_mix`, `/songs/{id}/…`, `/albums/{id}/…`, `/artists/{id}/…`, `/playlists/{id}/…`.
pub async fn by_id(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = larafin_item_query::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /playlists/{id}/instant_mix`: Jellyfin looks the id up as a `Playlist`, so any other item is a 404.
pub async fn by_playlist(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = larafin_item_query::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    if item.kind != "Playlist" {
        return Err(laravel::abort(404));
    }
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /artists/instant_mix?id=`.
pub async fn by_query(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = larafin_item_query::find_visible(parse_id(&query.id.or_abort(400)?).or_abort(400)?, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /music_genres/{name}/instant_mix`.
pub async fn genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // An unknown name mixes nothing, as Jellyfin's empty genre.
    let genres = Genre::query().filter(Genre::name.eq(name)).pluck(Genre::id).await?;
    mix(&user, server_id(), None, genres, query.limit, shape).await
}

/// `GET /music_genres/instant_mix?id=`.
pub async fn genre_by_query(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&query.id.or_abort(400)?).or_abort(400)?;
    // Jellyfin looks the id up as any item: a genre mixes its tracks, anything else mixes as it does on its own route.
    if let Some(genre) = Genre::query().filter(Genre::id.eq(id)).first().await? {
        return mix(&user, server_id(), None, vec![genre.id], query.limit, shape).await;
    }
    let item = larafin_item_query::find_visible(id, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}
