use std::collections::HashMap;

use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::config::server::Server;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, User, UserItem};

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
pub async fn seasons(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let series = series_or_404(&id).await?;
    let seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).order_by(Item::index_number).get().await?;
    let items = listing::resources(&seasons, &user, &server.id).await?;
    Ok(Json(Pascal(Page { total_record_count: items.len() as u64, start_index: 0, items })))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let series = series_or_404(&id).await?;
    let mut query = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode"));
    if let Some(season_id) = filters.season_id {
        query = query.filter(Item::parent_id.eq(season_id));
    }
    if let Some(season) = filters.season {
        query = query.filter(Item::parent_index_number.eq(season));
    }
    let total_record_count = query.clone().count().await?;
    let query = query.order_by(Item::parent_index_number).order_by(Item::index_number).offset(filters.start_index.unwrap_or(0));
    let query = match filters.limit {
        Some(limit) => query.limit(limit),
        None => query,
    };
    let episodes = query.get().await?;
    let items = listing::resources(&episodes, &user, &server.id).await?;
    Ok(Json(Pascal(Page { items, total_record_count, start_index: filters.start_index.unwrap_or(0) })))
}

/// `GET /Shows/NextUp`: per show watched by the user, the first unplayed episode after the last played one.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let played: HashMap<Uuid, Option<Timestamp>> = UserItem::query()
        .filter(UserItem::user_id.eq(user.id) & UserItem::played.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|d| (d.item_id, d.last_played_at))
        .collect();
    let ids: Vec<Uuid> = played.keys().copied().collect();
    let watched = Item::query().filter(Item::id.is_in(&ids) & Item::kind.eq("Episode")).get().await?;

    let mut recent: HashMap<Uuid, Timestamp> = HashMap::new();
    for episode in &watched {
        if let (Some(series), Some(at)) = (episode.series_id, played[&episode.id]) {
            recent.entry(series).and_modify(|t| *t = (*t).max(at)).or_insert(at);
        }
    }
    let mut shows: Vec<(Uuid, Timestamp)> = recent.into_iter().filter(|(series, _)| filters.series_id.is_none_or(|id| id == *series)).collect();
    shows.sort_by(|a, b| b.1.cmp(&a.1));

    let series_ids: Vec<Uuid> = shows.iter().map(|(id, _)| *id).collect();
    let mut by_series: HashMap<Uuid, Vec<Item>> = HashMap::new();
    for episode in Item::query()
        .filter(Item::series_id.is_in(&series_ids) & Item::kind.eq("Episode") & Item::parent_index_number.gt(0))
        .order_by(Item::parent_index_number)
        .order_by(Item::index_number)
        .get()
        .await?
    {
        by_series.entry(episode.series_id.unwrap_or_default()).or_default().push(episode);
    }
    let mut next: Vec<Item> = shows
        .iter()
        .filter_map(|(series, _)| {
            let episodes = by_series.remove(series)?;
            let last = episodes.iter().rposition(|e| played.contains_key(&e.id))?;
            episodes.into_iter().skip(last + 1).find(|e| !played.contains_key(&e.id))
        })
        .collect();
    let total_record_count = next.len() as u64;
    next.truncate(filters.limit.unwrap_or(20) as usize);
    let items = listing::resources(&next, &user, &server.id).await?;
    Ok(Json(Pascal(Page { total_record_count, start_index: 0, items })))
}
