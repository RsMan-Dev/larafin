//! The genres: the filter that tags items by genre, the genre counts, and one genre by its name.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::model::row;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::name_id::name_id;
use larafin_db::{Genre, Item, User};
use larafin_item_query::ItemQuery;
use larafin_json::Json;
use larafin_settings::server_id;

use super::counts::{NameCounts, Tally, episodes_per_series, scoped};
use super::detail::{NameDetail, name_detail};
use super::favorites::favorite_names;
use super::named::{Named, name_user_data};

/// Holds for a genre of at least one of the `matching` items. EXISTS stops at each genre's first video (0.05 ms for movies,
/// where IN walks them all, 0.7 ms); tracks and albums are rarer, so IN walks only them (2.4 to 0.02 ms without music).
pub fn tagging(matching: db::Builder<Item>, query: &ItemQuery) -> db::Condition {
    let music = query.include_item_types.as_deref().is_some_and(|kinds| { let kinds = larafin_media_source::csv(kinds); !kinds.is_empty() && kinds.iter().all(|k| k.eq_ignore_ascii_case("Audio") || k.eq_ignore_ascii_case("MusicAlbum")) });
    if music {
        return Genre::id.is_in(db::table("genre_item").select(["genre_id"]).filter(col("item_id").is_in(matching.select_column(Item::id))));
    }
    let items = matching.filter(col("items.id").eq(col("genre_item.item_id")));
    db::exists(db::table("genre_item").filter(col("genre_item.genre_id").eq(col("genres.id"))).filter(db::exists(items)))
}

/// Genre counts of `ids`: their direct items, then the episodes of a series that carries the genre but not the episode.
pub async fn genre_counts(user: &User, query: &ItemQuery, ids: &[Uuid]) -> laravel::Result<Tally> {
    let conds = scoped(user, query).await?;
    let direct = conds.clone().into_iter().fold(db::table("genre_item").join("items", col("items.id").eq(col("genre_item.item_id"))), |q, c| q.filter(c));
    let direct = direct.filter(col("genre_item.genre_id").is_in(ids)).group_by(["genre_item.genre_id", "items.kind", "items.series_id"]).select(("genre_item.genre_id", "items.kind", "items.series_id", col("*").count().alias("total"))).get::<(Uuid, String, Option<Uuid>, i64)>().await?;
    // Summed here rather than joined: SQLite otherwise walks every episode once per genre.
    let series: Vec<(Uuid, Uuid)> = db::table("genre_item").join("items", col("items.id").eq(col("genre_item.item_id")))
        .filter(col("items.kind").eq("Series") & col("genre_item.genre_id").is_in(ids))
        .select(["genre_item.genre_id", "genre_item.item_id"]).get().await?;
    let series_ids: Vec<Uuid> = series.iter().map(|(_, s)| *s).collect();
    let episodes = episodes_per_series(conds, &series_ids).await?;
    let mut tally = Tally::new();
    let mut own: HashMap<(Uuid, Uuid), u64> = HashMap::new();
    for (genre, kind, series_id, total) in direct {
        if let (true, Some(s)) = (kind == "Episode", series_id) {
            *own.entry((genre, s)).or_default() += total as u64;
        }
        *tally.entry(genre.simple().to_string()).or_default().entry(kind).or_default() += total as u64;
    }
    for (genre, s) in series {
        let inherited = episodes.get(&s).copied().unwrap_or(0).saturating_sub(own.get(&(genre, s)).copied().unwrap_or(0));
        if inherited > 0 {
            *tally.entry(genre.simple().to_string()).or_default().entry("Episode".to_owned()).or_default() += inherited;
        }
    }
    Ok(tally)
}

/// `GET /genres/{name}`: one genre with its counts; an unknown name is a genre without items, as Jellyfin makes one.
pub async fn genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, name: Params<String>, query: Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    genre_of("Genre", auth, name, query).await
}

/// A genre by its name, or by its slug: `-` stands for the `&`, `/` or `?` of the name, as Jellyfin's `GetItemFromSlugName` tries them.
pub(crate) async fn genre_named(name: &str) -> laravel::Result<Option<Genre>> {
    let mut candidates = vec![name.to_owned()];
    if name.contains('-') {
        candidates.extend(['&', '/', '?'].map(|sep| name.replace('-', &sep.to_string())));
    }
    for candidate in candidates {
        if let Some(genre) = Genre::query().filter(Genre::name.eq(candidate)).first().await? {
            return Ok(Some(genre));
        }
    }
    Ok(None)
}

/// A genre answering as `kind` ("Genre" or "MusicGenre"), keyed `kind-name` like Jellyfin keys it.
pub async fn genre_of(kind: &'static str, Authenticated(user): Authenticated<User>, Params(name): Params<String>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let (id, name) = match genre_named(&name).await? {
        Some(genre) => (genre.id, genre.name),
        None => {
            // As Jellyfin's CreateItemByName, the genre is kept once asked for, with no item yet.
            let id = name_id("Genre", &name);
            Genre::insert(std::iter::once(row!(Genre { id, name: name.clone() }))).await?;
            (id, name)
        }
    };
    let tally = genre_counts(&user, &query, &[id]).await?;
    let id_text = id.simple().to_string();
    let favorite = favorite_names(&user).await?.contains(&id_text);
    let resource = Named { counts: NameCounts::of(Some(&tally), &id_text), ..Named::new(kind, id_text.clone(), &name, server_id(), Some(name_user_data(kind, &name, &id_text, favorite))) };
    Ok(Json(name_detail(resource, &name).await?))
}
