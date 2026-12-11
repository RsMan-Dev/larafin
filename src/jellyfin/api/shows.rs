use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use laravel::db::col;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::jellyfin::defaults;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::item_attributes::ItemView;
use crate::config::server::server_id;
use crate::jellyfin::api::items;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, Library, SeriesProgress, User};

#[laravel::query]
#[derive(schemars::JsonSchema)]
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
#[derive(schemars::JsonSchema)]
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

/// The first of Custom, Tvdb, Imdb the series has: its key within a library.
fn presentation_key(series: &Item) -> Option<(&'static str, String)> {
    ["Custom", "Tvdb", "Imdb"].into_iter().find_map(|name| series.provider_ids.as_ref()?.get(name).filter(|v| !v.is_empty()).map(|v| (name, v.clone())))
}

/// The series sharing this one's key in its library, this one first, when the library's automatic grouping is on (true by default).
/// A series the user may not see, by its rating or tags, stays out of the group.
async fn grouped_series(series: &Item, user: &User) -> laravel::Result<Vec<Uuid>> {
    let (Some(library_id), Some(key)) = (series.library_id, presentation_key(series)) else { return Ok(vec![series.id]) };
    let library = Library::find(library_id).await?;
    if !library.and_then(|l| l.options).and_then(|o| o["EnableAutomaticSeriesGrouping"].as_bool()).unwrap_or(true) {
        return Ok(vec![series.id]);
    }
    let others = Item::query().filter(Item::kind.eq("Series") & Item::library_id.eq(library_id) & Item::id.ne(series.id)).get().await?;
    let mut ids = vec![series.id];
    for other in others.iter().filter(|s| presentation_key(s).is_some_and(|k| k == key)) {
        if items::may_see(user, other).await? {
            ids.push(other.id);
        }
    }
    Ok(ids)
}

/// `GET /Shows/{id}/Seasons`: the series' seasons, specials included, by index.
pub async fn seasons(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let series = series_or_404(&id, &user).await?;
    let ids = grouped_series(&series, &user).await?;
    let conds = vec![Item::parent_id.is_in(&ids) & Item::kind.eq("Season")];
    let sorts = vec![col("index_number").asc(), col("sort_name").asc()];
    let mut seasons = match items::keys_without_playlists(&user, conds, sorts, 0, u64::MAX).await? {
        Some((keys, _)) => items::in_key_order(listing::eager_series(Item::query(), &shape, &user), keys).await?,
        None => listing::eager_series(Item::query().filter(Item::parent_id.is_in(&ids) & Item::kind.eq("Season")), &shape, &user).get().await?,
    };
    // Like Jellyfin, a season without a number comes last.
    seasons.sort_by_key(|s| (s.index_number.is_none(), s.index_number));
    let total_record_count = seasons.len() as u64;
    let view = listing::view(&mut seasons, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: seasons, total_record_count, start_index: 0, owner_id: None }))
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let series = series_or_404(&id, &user).await?;
    let ids = grouped_series(&series, &user).await?;
    // Like the controller: `seasonId` wins, `season` is the first season with that number, an unknown one has no episodes.
    let seasons = Item::query().filter(Item::parent_id.is_in(&ids) & Item::kind.eq("Season")).order_by(Item::sort_name).order_by(Item::id);
    let season = match (filters.season_id, filters.season) {
        (Some(id), _) => Some(seasons.filter(Item::id.eq(id)).first().await?),
        (None, Some(n)) => Some(seasons.filter(Item::index_number.eq(n)).first().await?),
        (None, None) => None,
    };
    // A numbered season with DisplaySpecialsWithinSeasons lists its aired episodes, specials among them, sorted in memory.
    let aired = match &season {
        Some(Some(season)) if season.index_number.is_some_and(|n| n != 0) && display_specials_within_seasons() => season.index_number,
        _ => None,
    };
    let mut ids = listed_episodes(&user, &ids, &season, aired).await?;
    // FilterForAdjacency, the controller's last filter: the episode and its neighbours, none if it is not listed.
    if let Some(at) = filters.adjacent_to {
        ids = ids.iter().position(|&id| id == at).map_or(Vec::new(), |p| ids[p.saturating_sub(1)..(p + 2).min(ids.len())].to_vec());
    }
    // `startItemId`: the list from that episode on (inclusive), before the paging; an unlisted one changes nothing.
    if let Some(p) = filters.start_item_id.and_then(|from| ids.iter().position(|&id| id == from)) {
        ids = ids[p..].to_vec();
    }
    let start = filters.start_index;
    let total = ids.len() as u64;
    let page: Vec<Uuid> = ids.into_iter().skip(start as usize).take(filters.limit.map_or(usize::MAX, |l| l as usize)).collect();
    let total_record_count = if shape.total() { total } else { start + page.len() as u64 };
    // Sorted in place by their place in the page: a map of the models would copy a long list again.
    let place: HashMap<Uuid, usize> = page.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut episodes = listing::eager(Item::query().filter(Item::id.is_in(&page)), &shape, &user).get().await?;
    episodes.sort_by_key(|e| place[&e.id]);
    let view = listing::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: start, owner_id: None }))
}

/// The episodes of `ids` the listing takes, in listing order: the search engine's when it runs, else SQL's.
async fn listed_episodes(user: &User, ids: &[Uuid], season: &Option<Option<Item>>, aired: Option<i32>) -> laravel::Result<Vec<Uuid>> {
    if let Some(found) = engine_episodes(user, ids, season, aired).await? {
        return Ok(found);
    }
    let base = Item::query().filter(Item::series_id.is_in(ids) & Item::kind.eq("Episode"));
    // `episode_order` keeps the listing: one season's episodes (unnumbered ones belong to the unnumbered season), else the series'.
    let query = match (season, aired) {
        (None, _) => base.filter(!Item::listing_position.is_null()).order_by(Item::listing_position),
        (Some(None), _) => base.filter(Item::id.is_in(Vec::<Uuid>::new())),
        (Some(Some(_)), Some(n)) => base.filter(Item::airs_after_season.eq(n) | (Item::airs_after_season.is_null() & (Item::airs_before_season.eq(n) | (Item::airs_before_season.is_null() & Item::parent_index_number.eq(n))))),
        (Some(Some(season)), None) => {
            let number = match season.index_number {
                Some(n) => Item::parent_index_number.eq(n),
                None => Item::parent_index_number.is_null(),
            };
            let query = base.filter(Item::parent_id.eq(season.id) | number);
            // Season 0 sorts by name, the others in aired order.
            if season.index_number == Some(0) { query.order_by(Item::sort_name).order_by(Item::id) } else { query.order_by(Item::aired_position) }
        }
    };
    if aired.is_some() {
        let mut listed = query.get().await?;
        listed.sort_by(aired_order);
        Ok(listed.iter().map(|e| e.id).collect())
    } else {
        query.pluck(Item::id).await
    }
}

/// `listed_episodes` from the search engine: `None` when it does not run. Unnumbered-season episodes are filtered after loading.
async fn engine_episodes(user: &User, ids: &[Uuid], season: &Option<Option<Item>>, aired: Option<i32>) -> laravel::Result<Option<Vec<Uuid>>> {
    let series = Item::series_id.is_in(ids) & Item::kind.eq("Episode");
    let (conds, sorts) = match (season, aired) {
        (None, _) => (series, vec![col("listing_position").asc()]),
        (Some(None), _) => return Ok(Some(Vec::new())),
        (Some(Some(_)), Some(n)) => {
            let aired_in = Item::airs_after_season.eq(n) | (Item::airs_after_season.is_null() & (Item::airs_before_season.eq(n) | (Item::airs_before_season.is_null() & Item::parent_index_number.eq(n))));
            (series & aired_in, vec![col("sort_name").asc()])
        }
        (Some(Some(season)), None) => {
            let number = match season.index_number {
                Some(n) => Item::parent_index_number.eq(n),
                None => Item::parent_index_number.is_null(),
            };
            // Season 0 sorts by name, the others in aired order.
            let sort = if season.index_number == Some(0) { col("sort_name") } else { col("aired_position") };
            (series & (Item::parent_id.eq(season.id) | number), vec![sort.asc()])
        }
    };
    let Some((keys, _)) = items::keys_without_playlists(user, vec![conds], sorts, 0, u64::MAX).await? else { return Ok(None) };
    let mut listed = items::in_key_order(Item::query(), keys).await?;
    match (season, aired) {
        (None, _) => listed.retain(|e| e.listing_position.is_some()),
        (Some(Some(_)), Some(_)) => listed.sort_by(aired_order),
        _ => {}
    }
    Ok(Some(listed.iter().map(|e| e.id).collect()))
}

/// DisplaySpecialsWithinSeasons from the system settings, true until they are saved.
fn display_specials_within_seasons() -> bool {
    crate::jellyfin::access::saved("system")["DisplaySpecialsWithinSeasons"].as_bool().unwrap_or(true)
}

/// The episode's aired season: where it airs after or before, else its own season.
fn aired_season(e: &Item) -> Option<i32> {
    e.airs_after_season.or(e.airs_before_season).or(e.parent_index_number)
}

/// Jellyfin's AiredEpisodeOrderComparer: a numbered season's episodes, a special placed by its airs fields.
fn aired_order(x: &Item, y: &Item) -> Ordering {
    match (x.parent_index_number == Some(0), y.parent_index_number == Some(0)) {
        (true, true) => {
            let key = |e: &Item| {
                let after = if e.airs_after_season.is_some() { 1_000_000 } else { 0 };
                let season = i64::from(e.airs_after_season.or(e.airs_before_season).unwrap_or(0));
                season * 1_000_000_000 + after + i64::from(e.airs_before_episode.unwrap_or(0)) * 1000 + i64::from(e.index_number.unwrap_or(0))
            };
            key(x).cmp(&key(y)).then_with(|| x.sort_name.cmp(&y.sort_name))
        }
        (false, false) => {
            let key = |e: &Item| i64::from(aired_season(e).unwrap_or(-1)) * 1000 + i64::from(e.index_number.unwrap_or(-1));
            key(x).cmp(&key(y)).then_with(|| x.premiere_date.cmp(&y.premiere_date))
        }
        (false, true) => normal_before_special(x, y),
        (true, false) => normal_before_special(y, x).reverse(),
    }
}

/// A normal episode against a special: by the special's season, then before or after its episode.
fn normal_before_special(x: &Item, y: &Item) -> Ordering {
    let y_season = y.airs_after_season.or(y.airs_before_season).unwrap_or(-1);
    let x_season = aired_season(x).unwrap_or(-1);
    if x_season != y_season {
        return x_season.cmp(&y_season);
    }
    if y.airs_after_season.is_some() {
        return Ordering::Less;
    }
    let Some(y_episode) = y.airs_before_episode else { return Ordering::Greater };
    match x.index_number {
        None => Ordering::Equal,
        Some(i) if i == y_episode => Ordering::Greater,
        Some(i) => i.cmp(&y_episode),
    }
}

/// `GET /Shows/NextUp`: per show whose last episode was finished, the next unplayed one, most recent first.
pub async fn next_up(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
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
        cursors = cursors.filter(SeriesProgress::position_ms.eq(0));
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
        rows.sort_by_key(|a| std::cmp::Reverse(a.1));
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
    let place: HashMap<Uuid, usize> = ids.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut episodes = listing::eager(Item::query().filter(Item::id.is_in(&ids)), &shape, &user).get().await?;
    episodes.sort_by_key(|e| place[&e.id]);
    let view = listing::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: start, owner_id: None }))
}

/// `GET /Shows/Upcoming`: episodes airing after today, soonest first.
pub async fn upcoming(Authenticated(user): Authenticated<User>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let limit = filters.limit.unwrap_or(48);
    let conds = vec![Item::kind.eq("Episode") & Item::premiere_date.gt(laravel::time::today())];
    let query = Item::query().filter(Item::kind.eq("Episode") & Item::premiere_date.gt(laravel::time::today()) & items::visible(&user).await?);
    let mut episodes = match items::keys_without_playlists(&user, conds, vec![col("premiere_date").asc()], 0, limit).await? {
        Some((keys, _)) => items::in_key_order(listing::eager(Item::query(), &shape, &user), keys).await?,
        None => listing::eager(query.order_by(Item::premiere_date).limit(limit), &shape, &user).get().await?,
    };
    let total_record_count = episodes.len() as u64;
    let view = listing::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes, total_record_count, start_index: 0, owner_id: None }))
}
