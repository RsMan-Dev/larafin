use std::collections::HashMap;

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::config::server::Server;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, User};

#[laravel::query]
pub struct EpisodeFilters {
    season_id: Option<Uuid>,
    season: Option<i32>,
    start_index: Option<u64>,
    limit: Option<u64>,
}

#[laravel::query]
pub struct NextUpFilters {
    series_id: Option<Uuid>,
    limit: Option<u64>,
}

async fn series_or_404(id: &str) -> laravel::Result<Item> {
    let id = parse_id(id).or_abort(404)?;
    Ok(Item::first_where(Item::id.eq(id) & Item::kind.eq("Series")).await?.or_abort(404)?)
}

/// `GET /Shows/{id}/Seasons`: the series' seasons, specials included, by index.
pub async fn seasons(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let series = series_or_404(&id).await?;
    let mut seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).get().await?;
    // Like Jellyfin, a season without a number comes last.
    seasons.sort_by_key(|s| (s.index_number.is_none(), s.index_number));
    let items = listing::resources(&seasons, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items }))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let series = series_or_404(&id).await?;
    // Like Jellyfin: by ParentIndexNumber*1000+IndexNumber, unnumbered episodes last whatever their season. Sorted here, so the NULLs never depend on the driver.
    // Tuple of four columns: the model query selects one column or whole rows.
    let mut keys: Vec<(Uuid, Option<i32>, Option<i32>, String)> = db::table("items")
        .select(["id", "parent_index_number", "index_number", "sort_name"])
        .filter(col("series_id").eq(series.id) & col("kind").eq("Episode"))
        .when_some(filters.season_id, |q, id| q.filter(col("parent_id").eq(id)))
        .when_some(filters.season, |q, n| q.filter(col("parent_index_number").eq(n)))
        .get()
        .await?;
    keys.sort_by_cached_key(|(id, season, number, name)| {
        let aired = season.zip(*number).map(|(s, n)| i64::from(s) * 1000 + i64::from(n));
        (aired.is_none(), aired, name.clone(), *id)
    });
    let start = filters.start_index.unwrap_or(0) as usize;
    let page: Vec<Uuid> = keys.iter().map(|k| k.0).skip(start).take(filters.limit.map_or(usize::MAX, |l| l as usize)).collect();
    let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&page)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let episodes: Vec<Item> = page.iter().filter_map(|id| loaded.remove(id)).collect();
    let total_record_count = if shape.total() { keys.len() } else { start + episodes.len() } as u64;
    let items = listing::resources(&episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { items, total_record_count, start_index: start as u64 }))
}

/// `GET /Shows/NextUp`: per show watched by the user, the first unplayed episode after the last played one.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let mut next = Item::next_up(&user, filters.series_id).await?;
    let total_record_count = next.len() as u64;
    if let Some(limit) = filters.limit {
        next.truncate(limit as usize);
    }
    let items = listing::resources(&next, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count, start_index: 0, items }))
}

/// `GET /Shows/Upcoming`: episodes airing after today, soonest first.
pub async fn upcoming(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let query = Item::query().filter(Item::kind.eq("Episode") & Item::premiere_date.gt(laravel::time::today()));
    let episodes = query.order_by(Item::premiere_date).limit(filters.limit.unwrap_or(48)).get().await?;
    let items = listing::resources(&episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items }))
}
