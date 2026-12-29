use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{Genre, Item, Library, User};
use larafin_item_query::{ItemQuery, conditions, engine_facets};
use larafin_json::Json;
use larafin_names::{distinct_tags, tagging};

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Filters {
    genres: Vec<String>,
    tags: Vec<String>,
    official_ratings: Vec<String>,
    years: Vec<i32>,
}

/// `GET /items/filters`: the genres, official ratings and years of the items under a parent.
pub async fn filters(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Filters>> {
    let user = choice.user(me).await?;
    if let Some(mut facets) = engine_facets(&user, &query, &["genres", "official_rating", "tags", "year"]).await? {
        let mut values = |field: &str| facets.remove(field).unwrap_or_default();
        // The genres come in the database's order, as SQL sorts them; the ratings and years by value.
        let genres = Genre::query().filter(Genre::name.is_in(values("genres"))).order_by(Genre::name).pluck(Genre::name).await?;
        let mut official_ratings: Vec<String> = values("official_rating").into_iter().filter(|r| !r.is_empty()).collect();
        official_ratings.sort_unstable();
        let mut years: Vec<i32> = values("year").iter().filter_map(|y| y.parse().ok()).filter(|y| *y > 0).collect();
        years.sort_unstable();
        return Ok(Json(Filters { genres, tags: distinct_tags(values("tags").iter().map(String::as_str)), official_ratings, years }));
    }
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // Independent reads: joined, they go down the connection's pipeline together.
    let (genres, ratings, tags, years) = tokio::try_join!(
        Genre::query().filter(tagging(matching.clone(), &query)).order_by(Genre::name).pluck(Genre::name),
        matching.clone().filter(!Item::official_rating.is_null() & !Item::official_rating.eq("")).distinct().order_by(Item::official_rating).pluck(Item::official_rating),
        matching.clone().filter(!Item::tags.is_null()).pluck(Item::tags),
        matching.clone().filter(!Item::year.is_null()).distinct().order_by(Item::year).pluck(Item::year),
    )?;
    let ratings: Vec<String> = ratings.into_iter().flatten().collect();
    let years: Vec<i32> = years.into_iter().flatten().filter(|y| *y > 0).collect();
    Ok(Json(Filters { genres, tags: distinct_tags(tags.iter().flatten().flat_map(|list| list.iter()).map(String::as_str)), official_ratings: ratings, years }))
}

#[derive(Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Counts {
    artist_count: u64,
    program_count: u64,
    trailer_count: u64,
    game_count: u64,
    song_count: u64,
    album_count: u64,
    music_video_count: u64,
    book_count: u64,
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
    box_set_count: u64,
    item_count: u64,
}

/// `GET /items/counts`: the items the user sees (with `isFavorite`, only their favorites or the others), by type.
pub async fn counts(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Counts>> {
    let user = choice.user(me).await?;
    // The grouped count: the model query has no group_by or aggregate select.
    let rows = conditions(&user, &query).await?.into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .select(("kind", col("*").count().alias("total")))
        .group_by(["kind"])
        .get::<KindCount>()
        .await?;
    let libraries = if query.take_favorite().0 == Some(true) { 0 } else { Library::query().get().await?.iter().filter(|l| larafin_item_query::library_allowed(&user, Some(l.id))).count() as u64 };
    let of = |kind: &str| rows.iter().find(|r| r.kind == kind).map_or(0, |r| r.total as u64);
    Ok(Json(Counts {
        movie_count: of("Movie"),
        series_count: of("Series"),
        episode_count: of("Episode"),
        box_set_count: of("BoxSet"),
        artist_count: of("MusicArtist"),
        song_count: of("Audio"),
        album_count: of("MusicAlbum"),
        trailer_count: of("Trailer"),
        music_video_count: of("MusicVideo"),
        program_count: of("Program"),
        game_count: of("Game"),
        book_count: of("Book"),
        // Jellyfin sums every type, folders included: the user's library folders are items of their own.
        item_count: rows.iter().map(|r| r.total as u64).sum::<u64>() + libraries,
    }))
}

#[derive(db::FromRow)]
pub(crate) struct KindCount {
    kind: String,
    total: i64,
}
