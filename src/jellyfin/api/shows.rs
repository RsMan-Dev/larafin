use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::jellyfin::defaults;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::item_attributes::ItemView;
use crate::config::server::Server;
use crate::jellyfin::api::items;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, SeriesProgress, User};

#[laravel::query]
#[serde(rename_all = "camelCase")]
pub struct EpisodeFilters {
    season_id: Option<Uuid>,
    season: Option<i32>,
    adjacent_to: Option<Uuid>,
    start_item_id: Option<Uuid>,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
}

#[laravel::query]
#[serde(rename_all = "camelCase")]
pub struct NextUpFilters {
    series_id: Option<Uuid>,
    limit: Option<u64>,
    parent_id: Option<Uuid>,
    next_up_date_cutoff: Option<String>,
    #[serde(default)]
    start_index: u64,
    #[serde(default = "defaults::yes")]
    enable_total_record_count: bool,
    #[serde(default = "defaults::yes")]
    enable_resumable: bool,
    #[serde(default)]
    enable_rewatching: bool,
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
pub async fn seasons(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let series = series_or_404(&id, &user).await?;
    let mut seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).get().await?;
    // Like Jellyfin, a season without a number comes last.
    seasons.sort_by_key(|s| (s.index_number.is_none(), s.index_number));
    let total_record_count = seasons.len() as u64;
    let view = listing::view(&mut seasons, &user, &server.id, shape).await?;
    Ok(Scoped(view, Page { items: seasons, total_record_count, start_index: 0, owner_id: None }))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let series = series_or_404(&id, &user).await?;
    // Like the controller: `seasonId` wins, `season` is the first season with that number, an unknown one has no episodes.
    let seasons = Item::query().filter(Item::parent_id.eq(series.id) & Item::kind.eq("Season")).order_by(Item::sort_name).order_by(Item::id);
    let season = match (filters.season_id, filters.season) {
        (Some(id), _) => Some(seasons.filter(Item::id.eq(id)).first().await?),
        (None, Some(n)) => Some(seasons.filter(Item::index_number.eq(n)).first().await?),
        (None, None) => None,
    };
    let base = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode"));
    // `episode_order` keeps the listing: one season's episodes (unnumbered ones belong to the unnumbered season), else the series'.
    let mut query = match season {
        None => base.filter(!Item::listing_position.is_null()).order_by(Item::listing_position),
        Some(None) => base.filter(Item::id.is_in(Vec::<Uuid>::new())),
        Some(Some(season)) => {
            let number = match season.index_number {
                Some(n) => Item::parent_index_number.eq(n),
                None => Item::parent_index_number.is_null(),
            };
            let query = base.filter(Item::parent_id.eq(season.id) | number);
            // Season 0 sorts by name, the others in aired order.
            if season.index_number == Some(0) { query.order_by(Item::sort_name).order_by(Item::id) } else { query.order_by(Item::aired_position) }
        }
    };
    // FilterForAdjacency, the controller's last filter: the episode and its neighbours, none if it is not listed.
    if let Some(at) = filters.adjacent_to {
        let ids: Vec<Uuid> = query.pluck(Item::id).await?;
        let near = ids.iter().position(|&id| id == at).map_or(&[][..], |p| &ids[p.saturating_sub(1)..(p + 2).min(ids.len())]);
        query = query.filter(Item::id.is_in(near));
    }
    // `startItemId`: the list from that episode on (inclusive), before the paging; an unlisted one changes nothing.
    if let Some(from) = filters.start_item_id {
        let ids: Vec<Uuid> = query.pluck(Item::id).await?;
        if let Some(p) = ids.iter().position(|&id| id == from) {
            query = query.filter(Item::id.is_in(&ids[p..]));
        }
    }
    let start = filters.start_index;
    let total = if shape.total() { Some(query.count().await?) } else { None };
    let mut episodes = query.offset(start).when(filters.limit.is_some(), |q| q.limit(filters.limit.unwrap_or(0))).get().await?;
    let total_record_count = total.unwrap_or(start + episodes.len() as u64);
    let view = listing::view(&mut episodes, &user, &server.id, shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: start, owner_id: None }))
}

/// `GET /Shows/NextUp`: per show whose last episode was finished, the next unplayed one, most recent first.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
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
    if !filters.enable_resumable {
        cursors = cursors.filter(SeriesProgress::position_seconds.eq(0));
    }
    if let Some(parent) = filters.parent_id {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(Item::library_id.eq(parent)).select_column(Item::id)));
    }
    if items::restricted(&user) {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(items::visible(&user).await?).select_column(Item::id)));
    }
    let start = filters.start_index;
    // Like Jellyfin, no limit or a limit of 0 lists every show.
    let limit = filters.limit.filter(|limit| *limit > 0);
    let (ids, total): (Vec<Uuid>, u64) = if filters.enable_rewatching {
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
        let total = if !filters.enable_total_record_count { 0 } else { cursors.count().await? };
        let mut page = cursors.order_by(SeriesProgress::last_played_at.desc()).offset(start);
        if let Some(limit) = limit {
            page = page.limit(limit);
        }
        (page.get().await?.iter().map(|row| row.episode_id).collect(), total)
    };
    let total_record_count = if !filters.enable_total_record_count { 0 } else { total };
    let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&ids)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let mut episodes: Vec<Item> = ids.iter().filter_map(|id| loaded.remove(id)).collect();
    let view = listing::view(&mut episodes, &user, &server.id, shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: start, owner_id: None }))
}

/// `GET /Shows/Upcoming`: episodes airing after today, soonest first.
pub async fn upcoming(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let query = Item::query().filter(Item::kind.eq("Episode") & Item::premiere_date.gt(laravel::time::today()) & items::visible(&user).await?);
    let mut episodes = query.order_by(Item::premiere_date).limit(filters.limit.unwrap_or(48)).get().await?;
    let total_record_count = episodes.len() as u64;
    let view = listing::view(&mut episodes, &user, &server.id, shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: 0, owner_id: None }))
}
