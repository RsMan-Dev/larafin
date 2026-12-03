use laravel::config::Section;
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
    let seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).order_by(Item::index_number).get().await?;
    let items = listing::resources(&seasons, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items }))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let series = series_or_404(&id).await?;
    let mut query = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode"));
    if let Some(season_id) = filters.season_id {
        query = query.filter(Item::parent_id.eq(season_id));
    }
    if let Some(season) = filters.season {
        query = query.filter(Item::parent_index_number.eq(season));
    }
    let counted = query.clone();
    let query = query.order_by(Item::parent_index_number).order_by(Item::index_number).offset(filters.start_index.unwrap_or(0));
    let query = match filters.limit {
        Some(limit) => query.limit(limit),
        None => query,
    };
    let episodes = query.get().await?;
    let total_record_count = listing::total_for(&shape, &counted, filters.start_index.unwrap_or(0), filters.limit, episodes.len()).await?;
    let items = listing::resources(&episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { items, total_record_count, start_index: filters.start_index.unwrap_or(0) }))
}

/// `GET /Shows/NextUp`: per show watched by the user, the first unplayed episode after the last played one.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let mut next = Item::next_up(&user, filters.series_id).await?;
    let total_record_count = next.len() as u64;
    next.truncate(filters.limit.unwrap_or(20) as usize);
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
