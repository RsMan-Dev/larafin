use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::config::server::Server;
use crate::jellyfin::api::items;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, SeriesProgress, User};

#[laravel::query]
pub struct EpisodeFilters {
    season_id: Option<Uuid>,
    season: Option<i32>,
    adjacent_to: Option<Uuid>,
    start_index: Option<u64>,
    limit: Option<u64>,
}

#[laravel::query]
pub struct NextUpFilters {
    series_id: Option<Uuid>,
    limit: Option<u64>,
    parent_id: Option<Uuid>,
    next_up_date_cutoff: Option<String>,
    start_index: Option<u64>,
    enable_total_record_count: Option<bool>,
    enable_resumable: Option<bool>,
    enable_rewatching: Option<bool>,
}

async fn series_or_404(id: &str, user: &User) -> laravel::Result<Item> {
    let id = parse_id(id).or_abort(404)?;
    let series = Item::first_where(Item::id.eq(id) & Item::kind.eq("Series")).await?.or_abort(404)?;
    if !items::may_see(user, &series).await? {
        return Err(laravel::abort(404));
    }
    Ok(series)
}

/// `GET /Shows/{id}/Seasons`: the series' seasons, specials included, by index.
pub async fn seasons(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let series = series_or_404(&id, &user).await?;
    let mut seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).get().await?;
    // Like Jellyfin, a season without a number comes last.
    seasons.sort_by_key(|s| (s.index_number.is_none(), s.index_number));
    let items = listing::resources(&mut seasons, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items }))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let series = series_or_404(&id, &user).await?;
    // Seen on Jellyfin: seasons by SortName, each season's episodes in aired order; an episode keeps its last listing.
    let mut seasons: Vec<(Uuid, Option<i32>, String)> = db::table("items").select(["id", "index_number", "sort_name"]).filter(col("parent_id").eq(series.id) & col("kind").eq("Season")).get().await?;
    seasons.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
    // Like the controller: `seasonId` wins, `season` is the first season with that number, an unknown one has no episodes.
    let mut walk: Vec<(Uuid, Option<i32>)> = match (filters.season_id, filters.season) {
        (Some(id), _) => seasons.iter().filter(|s| s.0 == id).map(|s| (s.0, s.1)).collect(),
        (None, Some(n)) => seasons.iter().filter(|s| s.1 == Some(n)).take(1).map(|s| (s.0, s.1)).collect(),
        (None, None) => seasons.iter().map(|s| (s.0, s.1)).collect(),
    };
    let all = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode")).get().await?;
    // Jellyfin files a seasonless episode in a virtual "Season Unknown", listed last; ours stay under the series.
    if filters.season_id.is_none() && filters.season.is_none() && all.iter().any(|e| e.parent_id == Some(series.id)) {
        walk.push((series.id, None));
    }
    let mut ordered: Vec<usize> = Vec::new();
    for (season, index) in walk {
        let zero = index == Some(0);
        // Unnumbered episodes also belong to the unnumbered season, which Jellyfin shows as virtual.
        let mut members: Vec<usize> = (0..all.len()).filter(|&i| all[i].parent_id == Some(season) || all[i].parent_index_number == index).collect();
        // Season 0 sorts by name; other seasons by aired order (specials first, unnumbered last), as Jellyfin does.
        members.sort_by(|&a, &b| {
            let key = |e: &Item| if zero { (0, 0) } else if e.parent_index_number == Some(0) { (0, i64::from(e.index_number.unwrap_or(0))) } else { (1, i64::from(e.parent_index_number.unwrap_or(-1)) * 1000 + i64::from(e.index_number.unwrap_or(-1))) };
            let (x, y) = (&all[a], &all[b]);
            key(x).cmp(&key(y)).then_with(|| x.sort_name.cmp(&y.sort_name)).then(x.id.cmp(&y.id))
        });
        ordered.extend(members);
    }
    // Jellyfin reverses, drops repeats and reverses back: an episode stays at its last listing.
    let mut seen = HashSet::new();
    let mut order: Vec<usize> = ordered.into_iter().rev().filter(|i| seen.insert(*i)).collect();
    order.reverse();
    // FilterForAdjacency, the controller's last filter: the episode and its neighbours, none if it is not listed.
    if let Some(at) = filters.adjacent_to {
        order = match order.iter().position(|&i| all[i].id == at) {
            Some(p) => order[p.saturating_sub(1)..(p + 2).min(order.len())].to_vec(),
            None => Vec::new(),
        };
    }
    let start = filters.start_index.unwrap_or(0) as usize;
    let page: Vec<usize> = order.iter().skip(start).take(filters.limit.map_or(usize::MAX, |l| l as usize)).copied().collect();
    let mut all: Vec<Option<Item>> = all.into_iter().map(Some).collect();
    let mut episodes: Vec<Item> = page.iter().filter_map(|&i| all[i].take()).collect();
    let total_record_count = if shape.total() { order.len() } else { start + episodes.len() } as u64;
    let items = listing::resources(&mut episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { items, total_record_count, start_index: start as u64 }))
}

/// `GET /Shows/NextUp`: per show whose last episode was finished, the next unplayed one, most recent first.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    // Kotlin sends a zoneless `LocalDateTime`, read as UTC like Jellyfin's server clock.
    let cutoff: Option<Timestamp> = filters.next_up_date_cutoff.as_deref().map(|t| t.parse().or_else(|_| format!("{t}Z").parse())).transpose().map_err(|_| laravel::abort(400))?;
    let mut cursors = SeriesProgress::query().filter(SeriesProgress::user_id.eq(user.id) & SeriesProgress::up_next.eq(true));
    if let Some(series) = filters.series_id {
        cursors = cursors.filter(SeriesProgress::series_id.eq(series));
    }
    if let Some(at) = cutoff {
        cursors = cursors.filter(SeriesProgress::last_played_at.ge(at));
    }
    // Like Jellyfin, `enableResumable=false` drops a show whose next episode was begun (the client lists it under Resume).
    if filters.enable_resumable == Some(false) {
        cursors = cursors.filter(SeriesProgress::position_seconds.eq(0));
    }
    if let Some(parent) = filters.parent_id {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(Item::library_id.eq(parent)).select_column(Item::id)));
    }
    if items::restricted(&user) {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(items::visible(&user).await?).select_column(Item::id)));
    }
    let start = filters.start_index.unwrap_or(0);
    // Like Jellyfin, no limit or a limit of 0 lists every show.
    let limit = filters.limit.filter(|limit| *limit > 0);
    let (ids, total): (Vec<Uuid>, u64) = if filters.enable_rewatching == Some(true) {
        let mut rows: Vec<(Uuid, Timestamp)> = cursors.get().await?.into_iter().map(|row| (row.episode_id, row.last_played_at)).collect();
        let again: Vec<(Uuid, Timestamp)> = SeriesProgress::rewatching(user.id, filters.series_id).await?.into_iter().map(|c| (c.2, c.5)).filter(|(_, at)| cutoff.is_none_or(|cut| *at >= cut)).collect();
        let mut kept = Item::query().filter(Item::id.is_in(again.iter().map(|(id, _)| *id).collect::<Vec<_>>()));
        if let Some(parent) = filters.parent_id {
            kept = kept.filter(Item::library_id.eq(parent));
        }
        if items::restricted(&user) {
            kept = kept.filter(items::visible(&user).await?);
        }
        let kept: HashSet<Uuid> = kept.pluck(Item::id).await?.into_iter().collect();
        rows.extend(again.into_iter().filter(|(id, _)| kept.contains(id)));
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        let total = rows.len() as u64;
        (rows.into_iter().skip(start as usize).take(limit.map_or(usize::MAX, |l| l as usize)).map(|(id, _)| id).collect(), total)
    } else {
        let total = if filters.enable_total_record_count == Some(false) { 0 } else { cursors.count().await? };
        let mut page = cursors.order_by(SeriesProgress::last_played_at.desc()).offset(start);
        if let Some(limit) = limit {
            page = page.limit(limit);
        }
        (page.get().await?.iter().map(|row| row.episode_id).collect(), total)
    };
    let total_record_count = if filters.enable_total_record_count == Some(false) { 0 } else { total };
    let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&ids)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let mut episodes: Vec<Item> = ids.iter().filter_map(|id| loaded.remove(id)).collect();
    let items = listing::resources(&mut episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { items, total_record_count, start_index: start }))
}

/// `GET /Shows/Upcoming`: episodes airing after today, soonest first.
pub async fn upcoming(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Page>> {
    let query = Item::query().filter(Item::kind.eq("Episode") & Item::premiere_date.gt(laravel::time::today()) & items::visible(&user).await?);
    let mut episodes = query.order_by(Item::premiere_date).limit(filters.limit.unwrap_or(48)).get().await?;
    let items = listing::resources(&mut episodes, &user, &server.id, &shape).await?;
    Ok(Json(Page { total_record_count: items.len() as u64, start_index: 0, items }))
}
