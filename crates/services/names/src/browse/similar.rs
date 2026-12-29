//! The similar items: the candidates of a movie, by what they share with it, and the random ones of other kinds.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_ids::parse_id;
use larafin_item_query::api_access::visible;
use larafin_item_query::{find_visible, restricted};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use super::paging::Paging;

/// `excludeArtistIds` of the similar items: the artists whose albums and tracks are left out.
#[laravel::query]
#[derive(schemars::JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct SimilarQuery {
    exclude_artist_ids: Option<String>,
}

/// `GET /items/{id}/similar`: as Jellyfin 12.4's local providers. A movie or trailer ranks items by shared genres,
/// tags, studios, directors and actors; a series, album, artist or track takes random items of its kind that share
/// a genre or a tag; anything else has none.
pub async fn similar(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(page): Query<Paging>, Query(shape): Query<Shape>, Query(exclude): Query<SimilarQuery>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    let item = find_visible(id, &user).await?.or_abort(404)?;
    // Bounded: the ranking keeps `3 × limit` candidates.
    let limit = page.limit.unwrap_or(50).min(1_000) as usize;
    let mut found = match item.kind.as_str() {
        "Movie" | "Trailer" => ranked(&item, &user, limit).await?,
        "Series" | "MusicAlbum" | "MusicArtist" | "Audio" => {
            let own: Vec<Uuid> = db::table("genre_item").filter(col("item_id").eq(id)).pluck("genre_id").await?;
            let tags = item.tags.as_ref().map(|t| t.value().clone()).unwrap_or_default();
            let mut shared = (!own.is_empty()).then(|| Item::id.is_in(db::table("genre_item").select(["item_id"]).filter(col("genre_id").is_in(own))));
            for tag in &tags {
                let has = Item::tags.json_contains(tag.as_str());
                shared = Some(match shared { Some(c) => c | has, None => has });
            }
            let Some(shared) = shared else { return Ok(Scoped(larafin_item_resources::view(&mut [], &user, server_id(), shape).await?, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None })) };
            let mut query = Item::query().filter(Item::kind.eq(item.kind.as_str()) & Item::id.ne(id) & Item::primary_version_id.is_null() & shared);
            // Jellyfin leaves out the tracks and albums whose artists or album artists are excluded; artists are kept by name here.
            let artists = larafin_ids::csv_ids(exclude.exclude_artist_ids.as_deref().unwrap_or_default());
            if !artists.is_empty() {
                for name in Item::query().filter(Item::id.is_in(artists)).pluck(Item::name).await? {
                    query = query.filter(!(Item::artists.json_contains(name.as_str()) | Item::album_artist_list.json_contains(name.as_str())));
                }
            }
            if restricted(&user) {
                query = query.filter(visible(&user).await?);
            }
            query.order_by(db::random()).limit(limit as u64).get().await?
        }
        _ => Vec::new(),
    };
    found.truncate(limit);
    let total_record_count = found.len() as u64;
    let view = larafin_item_resources::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

/// MovieSimilarItemsProvider: weights per shared value, the best `3 × limit` kept before the kind and access filters.
/// One statement scores them: a row per shared genre (10), tag (5), studio (5), director (50) or actor (15), summed per item.
pub async fn ranked(item: &Item, user: &User, limit: usize) -> laravel::Result<Vec<Item>> {
    // Jellyfin ranks only the wanted kinds: episodes sharing an actor would crowd the movies out.
    let kinds = || Item::kind.is_in(["Movie", "Trailer", "LiveTvProgram"]) & Item::primary_version_id.is_null();
    let mut branches = vec![
        db::table("genre_item").filter(col("genre_id").is_in(db::table("genre_item").select(["genre_id"]).filter(col("item_id").eq(item.id)))).select([col("item_id").alias("cand"), db::raw!("10").alias("w")]),
        db::table("item_person").filter(col("person_id").is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").eq(item.id) & col("kind").is_in(["Director"])))).select([col("item_id").alias("cand"), db::raw!("50").alias("w")]),
        db::table("item_person").filter(col("person_id").is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").eq(item.id) & col("kind").is_in(["Actor", "GuestStar"])))).select([col("item_id").alias("cand"), db::raw!("15").alias("w")]),
    ];
    if let Some(tags) = item.tags.as_ref().map(|t| t.value().clone()).filter(|t| !t.is_empty()) {
        branches.push(db::table("item_values").filter(col("kind").eq("tag") & col("value").is_in(tags)).select([col("item_id").alias("cand"), db::raw!("5").alias("w")]));
    }
    if let Some(studios) = item.studios.as_ref().map(|s| s.value().clone()).filter(|s| !s.is_empty()) {
        branches.push(db::table("item_values").filter(col("kind").eq("studio") & col("value").is_in(studios)).select([col("item_id").alias("cand"), db::raw!("5").alias("w")]));
    }
    // The kind filter joins before the grouping: the LIMIT must count only candidates of the wanted kinds.
    let best: Vec<Uuid> = db::table(db::sub(db::union_all(branches), "scored"))
        .join("items", col("items.id").eq(col("scored.cand")))
        .select([col("scored.cand").alias("id"), db::raw!("sum(scored.w)").alias("score")])
        .filter(kinds() & col("scored.cand").ne(item.id))
        .group_by(["scored.cand"])
        .order_by(db::raw!("sum(scored.w)").desc())
        .order_by(col("scored.cand"))
        .limit((limit * 3) as u64)
        .get::<(Uuid, i64)>()
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let rank: HashMap<Uuid, usize> = best.iter().enumerate().map(|(n, i)| (*i, n)).collect();
    let mut query = Item::query().filter(Item::id.is_in(best) & kinds());
    if restricted(user) {
        query = query.filter(visible(user).await?);
    }
    let mut items = query.get().await?;
    items.sort_by_key(|i| rank[&i.id]);
    Ok(items)
}
