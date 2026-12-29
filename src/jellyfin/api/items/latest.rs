use crate::jellyfin::api::users::UserChoice;
use std::collections::{HashMap, HashSet};

use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_settings::server_id;
use crate::jellyfin::api::items::{self, ItemQuery, conditions, conditions_and_engine, library_allowed, parent_of, restricted, visible};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::api::search::engine_driver;
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use crate::jellyfin::resources::parse_id;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::shape::Shape;
use crate::models::{Device, Item, Library, SeriesProgress, User};

/// `GET /items/latest`, as Jellyfin 12.4: the newest videos under the parent, else under the user's first library not
/// excluded from Latest, which picks the rule: a TV library gives one entry per series (`latest_shows`), a movie library
/// the newest versions, no library both. Episodes of one series then show as the series, counted in ChildCount.
pub async fn latest(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    let user = choice.user(me).await?;
    let config = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
    if config.hide_played_in_latest {
        query.is_played = query.is_played.or(Some(false));
    }
    query.recursive = Some(true);
    // Bounded: the scan below reads pages until `limit` shows are found.
    let limit = query.limit.unwrap_or(20).min(1_000) as usize;
    let grouped = query.group_items;
    let parent = match query.parent_id.as_deref().and_then(parse_id) {
        Some(id) => Some(parent_of(id).await?),
        None => None,
    };
    // The kind of the parent library, read with the conditions: a library's own id only, as `Library::find` did.
    let parent_kind = parent.as_ref().and_then(|p| p.library.as_ref().filter(|(l, _)| l.id == p.id).map(|(l, _)| l.kind.clone()));
    let has_parent = parent.is_some();
    // The filters SQL and the engine both get: kept apart so the engine's list can take the same ones.
    let mut extra = Vec::new();
    let kinds: Vec<String> = if has_parent {
        parent_kind.into_iter().collect()
    } else {
        let excluded: Vec<Uuid> = config.latest_items_excludes.iter().filter_map(|id| parse_id(id)).collect();
        if !excluded.is_empty() {
            extra.push(Item::library_id.is_null() | Item::library_id.is_not_in(excluded.clone()));
        }
        let libraries = Library::query().order_by(Library::name).get().await?;
        libraries.into_iter().filter(|l| library_allowed(&user, Some(l.id)) && !excluded.contains(&l.id)).map(|l| l.kind).collect()
    };
    // Named by the libraries' kinds when none is asked, as Jellyfin's UserViewManager; named, so collections are not read for it.
    query.include_item_types.get_or_insert_with(|| default_types(&kinds));
    let (mut conds, engine) = conditions_and_engine(&user, &query, parent).await?;
    conds.extend(extra.iter().cloned());
    let base = conds.iter().cloned().fold(Item::query(), |q, c| q.filter(c));
    let newest = |q: db::Builder<Item>, n: usize| q.filter(Item::primary_version_id.is_null()).order_by(Item::created_at.desc()).order_by(Item::id.desc()).limit(n as u64).get();
    // Shows are grouped when a shows library is among them, as latest_shows also reads the other kinds.
    let grouped_kind = if kinds.iter().any(|k| k == "tvshows") { Some("tvshows") } else { kinds.first().map(String::as_str) };
    let found = match (grouped, grouped_kind) {
        (true, Some("tvshows")) => latest_shows(&user, &conds, limit).await?,
        (true, Some("movies" | "music")) => match engine_latest(&user, engine.clone(), &extra, vec![col("created_micros").desc(), col("sort_name").desc()], limit).await? {
            Some(found) => found,
            None => newest(base, limit).await?,
        },
        // latest_shows reads SQL tables, so this branch stays whole in SQL: no engine/SQL mix in one request.
        (true, None) => {
            // Jellyfin's `SeriesName == null`; written on the kind so SQLite walks the created_at index, not every series_id null.
            let mut all = newest(base.clone().filter(Item::kind.ne("Episode") | Item::series_id.is_null()), limit).await?;
            all.extend(latest_shows(&user, &conds, limit).await?);
            all.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            all
        }
        _ => match engine_latest(&user, engine, &extra, vec![col("created_micros").desc(), col("sort_name").desc(), col("year").desc()], limit * 2).await? {
            Some(found) => found,
            None => base.order_by(Item::created_at.desc()).order_by(Item::sort_name.desc()).order_by(Item::year.desc()).limit(limit as u64 * 2).get().await?,
        },
    };
    let mut groups: Vec<(Option<Uuid>, Vec<Item>)> = Vec::new();
    for item in found {
        let container = item.series_id.filter(|_| grouped && item.kind == "Episode");
        match groups.iter().position(|g| container.is_some() && g.0 == container) {
            Some(n) => groups[n].1.push(item),
            None => groups.push((container, vec![item])),
        }
        if groups.len() >= limit {
            break;
        }
    }
    let ids: Vec<Uuid> = groups.iter().filter(|g| g.1.len() > 1).filter_map(|g| g.0).collect();
    let mut series: HashMap<Uuid, Item> = if ids.is_empty() { HashMap::new() } else { Item::query().filter(Item::id.is_in(&ids)).get().await?.into_iter().map(|i| (i.id, i)).collect() };
    let mut counts: HashMap<Uuid, u64> = HashMap::new();
    let mut items = Vec::new();
    for (container, mut members) in groups {
        match container.filter(|_| members.len() > 1).and_then(|c| series.remove(&c)) {
            Some(show) => {
                counts.insert(show.id, members.len() as u64);
                items.push(show);
            }
            None => items.push(members.swap_remove(0)),
        }
    }
    let mut view = listing::view(&mut items, &user, server_id(), shape).await?;
    view.grouped = counts;
    Ok(Scoped(view, items.into_iter().map(ItemResource).collect()))
}

/// The first `n` items of the engine conditions and `extra` in `sorts`, `None` when it can't run them (SQL then).
async fn engine_latest(user: &User, engine: Option<Vec<Condition>>, extra: &[Condition], sorts: Vec<db::Order>, n: usize) -> laravel::Result<Option<Vec<Item>>> {
    if engine_driver() != "embedded" {
        return Ok(None);
    }
    let Some(mut conds) = engine else { return Ok(None) };
    conds.extend(extra.iter().cloned());
    let Some((keys, _)) = items::engine_keys(user, conds, sorts, 0, n as u64).await? else { return Ok(None) };
    Ok(Some(items::in_key_order(Item::query(), keys).await?))
}

#[derive(db::FromRow)]
struct Added {
    id: Uuid,
    series_id: Uuid,
    parent_id: Option<Uuid>,
    created_at: Timestamp,
}

#[derive(db::FromRow)]
struct Children {
    owner: Uuid,
    children: i64,
}

/// How many items of `kind` each of `ids` holds through the `owner` column.
async fn count(kind: &str, owner: &str, ids: Vec<Uuid>) -> laravel::Result<HashMap<Uuid, usize>> {
    let rows: Vec<Children> = db::table("items").select((col(owner).alias("owner"), col("*").count().alias("children"))).filter(col("kind").eq(kind) & col(owner).is_in(ids)).group_by([owner]).get().await?;
    Ok(rows.into_iter().map(|r| (r.owner, r.children as usize)).collect())
}

/// GetLatestTvShowItems: for the `limit` series with the newest matching episodes, those added within a day of the
/// newest: one shows as itself, several of one season as the season (the series if it has one season, or if they are
/// the whole season), several seasons as the series. A container the user may not see falls back to the episode.
/// shortcut: Jellyfin groups by series name, so two shows of one name merge there; group by name if a client relies on it.
async fn latest_shows(user: &User, conds: &[Condition], limit: usize) -> laravel::Result<Vec<Item>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    // The conditions go on the table itself: `id in (subquery)` makes SQLite scan every item.
    let matching = || conds.iter().cloned().fold(db::table("items").filter(col("series_id").is_not_null()), |q, c| q.filter(c));
    // Newest first through the created_at index, until `limit` series are found and their day is behind.
    const PAGE: usize = 500;
    let day_before = |t: Timestamp| Timestamp::from_second(t.as_second() - 86_400);
    let (mut added, mut series, mut cutoff, mut offset): (Vec<Added>, Vec<Uuid>, Option<Timestamp>, u64) = (Vec::new(), Vec::new(), None, 0);
    'scan: loop {
        let page: Vec<Added> = matching().select(["id", "series_id", "parent_id", "created_at"]).order_by(col("created_at").desc()).order_by(col("id").desc()).offset(offset).limit(PAGE as u64).get().await?;
        let last = page.len() < PAGE;
        offset += PAGE as u64;
        for e in page {
            if cutoff.is_some_and(|c| e.created_at < c) {
                break 'scan;
            }
            if !series.contains(&e.series_id) {
                if series.len() == limit {
                    continue;
                }
                series.push(e.series_id);
                if series.len() == limit {
                    cutoff = Some(day_before(e.created_at)?);
                }
            }
            added.push(e);
        }
        if last {
            break;
        }
    }
    if added.is_empty() {
        return Ok(Vec::new());
    }
    // Per series: its newest episode, the date of it, and the seasons of the episodes added within a day of it.
    let mut shows: Vec<(Uuid, Uuid, Timestamp, Vec<Uuid>, usize)> = Vec::new();
    for e in &added {
        let n = match shows.iter().position(|s| s.0 == e.series_id) {
            Some(n) => n,
            None => {
                shows.push((e.series_id, e.id, e.created_at, Vec::new(), 0));
                shows.len() - 1
            }
        };
        let show = &mut shows[n];
        if e.created_at >= day_before(show.2)? {
            show.4 += 1;
            if let Some(season) = e.parent_id.filter(|s| !show.3.contains(s)) {
                show.3.push(season);
            }
        }
    }
    let episodes = count("Episode", "parent_id", shows.iter().flat_map(|s| s.3.clone()).collect()).await?;
    let seasons = count("Season", "series_id", shows.iter().map(|s| s.0).collect()).await?;
    let mut picks: Vec<(Uuid, Uuid, Timestamp)> = shows
        .iter()
        .map(|(series, episode, date, in_window, recent)| {
            let container = match in_window.as_slice() {
                [season] if *recent > 1 || Some(recent) == episodes.get(season) => Some(if seasons.get(series).copied().unwrap_or(1) > 1 { *season } else { *series }),
                [_, _, ..] => Some(*series),
                _ => None,
            };
            (container.unwrap_or(*episode), *episode, *date)
        })
        .collect();
    if restricted(user) {
        let containers: Vec<Uuid> = picks.iter().filter(|p| p.0 != p.1).map(|p| p.0).collect();
        let allowed: HashSet<Uuid> = Item::query().filter(Item::id.is_in(&containers) & visible(user).await?).pluck(Item::id).await?.into_iter().collect();
        picks.iter_mut().filter(|p| p.0 != p.1 && !allowed.contains(&p.0)).for_each(|p| p.0 = p.1);
    }
    let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(picks.iter().map(|p| p.0).collect::<Vec<_>>())).get().await?.into_iter().map(|i| (i.id, i)).collect();
    picks.sort_by_key(|a| std::cmp::Reverse((a.2, a.0)));
    Ok(picks.into_iter().filter_map(|p| loaded.remove(&p.0)).take(limit).collect())
}

/// `GET /user_items/resume`: the shows in progress, at their cursor, and the other videos with a saved position, most recent first; like Jellyfin, played ones count too.
pub async fn resume(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // Every playable item here is a video: an audio or book row is empty.
    let videos = query.media_types.as_deref().is_none_or(|types| types.is_empty() || larafin_media_source::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video")));
    if !videos {
        return Ok(Scoped(listing::view(&mut [], &user, server_id(), shape).await?, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None }));
    }
    let types = |list: Option<&str>| larafin_media_source::csv(list.unwrap_or_default());
    let (include, exclude) = (types(query.include_item_types.as_deref()), types(query.exclude_item_types.as_deref()));
    let keeps = |kind: &str| (include.is_empty() || include.iter().any(|t| t == kind)) && !exclude.iter().any(|t| t == kind);
    let limited = restricted(&user);
    let mut found: Vec<(Option<Timestamp>, Uuid)> = Vec::new();
    if keeps("Episode") {
        let mut cursors = SeriesProgress::query().filter(SeriesProgress::user_id.eq(user.id));
        if limited {
            cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(visible(&user).await?).select_column(Item::id)));
        }
        found.extend(cursors.get().await?.into_iter().map(|row| (Some(row.last_played_at), row.episode_id)));
    }
    // From the user's few rows in progress, never from every item of the library.
    let mut others = db::table("user_item")
        .join("items", col("items.id").eq(col("user_item.item_id")))
        .select(["user_item.last_played_at", "user_item.item_id"])
        .filter(col("user_item.user_id").eq(user.id) & col("user_item.position_ms").gt(0) & col("items.kind").ne("Episode"));
    if !include.is_empty() {
        others = others.filter(col("items.kind").is_in(&include));
    }
    if !exclude.is_empty() {
        others = others.filter(!col("items.kind").is_in(&exclude));
    }
    if limited {
        others = others.filter(col("user_item.item_id").is_in(Item::query().filter(visible(&user).await?).select_column(Item::id)));
    }
    found.extend(others.get::<(Option<Timestamp>, Uuid)>().await?);
    // As Jellyfin's resume: a parent or a term scopes the list recursively; without a parent, the libraries Latest excludes stay out.
    let excluded: Vec<Uuid> = if query.parent_id.is_none() { user.configuration.as_ref().map(|c| c.value().latest_items_excludes.iter().filter_map(|id| parse_id(id)).collect()).unwrap_or_default() } else { Vec::new() };
    let narrowed = query.parent_id.is_some() || query.search_term.is_some();
    if narrowed || !excluded.is_empty() {
        let mut keep = Item::query().filter(Item::id.is_in(found.iter().map(|f| f.1).collect::<Vec<_>>()));
        if narrowed {
            keep = conditions(&user, &ItemQuery { recursive: Some(true), ..query.clone() }).await?.into_iter().fold(keep, |q, c| q.filter(c));
        }
        if !excluded.is_empty() {
            let libraries: Vec<Uuid> = Library::query().get().await?.into_iter().filter(|l| library_allowed(&user, Some(l.id)) && !excluded.contains(&l.id)).map(|l| l.id).collect();
            keep = keep.filter(Item::library_id.is_in(libraries));
        }
        let kept: HashSet<Uuid> = keep.pluck(Item::id).await?.into_iter().collect();
        found.retain(|f| kept.contains(&f.1));
    }
    // As Jellyfin's excludeActiveSessions: what the user's devices play now steps aside.
    if query.exclude_active_sessions.unwrap_or(false) {
        let devices = Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null()).pluck(Device::id).await?;
        let (_, _, _, playing) = crate::jellyfin::api::remote::session_state(&devices).await?;
        let playing: HashSet<Uuid> = playing.into_iter().flatten().map(|p| p.item).collect();
        found.retain(|f| !playing.contains(&f.1));
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    let start = query.start_index as usize;
    let page: Vec<Uuid> = found.iter().skip(start).take(query.limit.map_or(usize::MAX, |l| l as usize)).map(|f| f.1).collect();
    let total_record_count = if shape.total() { found.len() } else { start + page.len() } as u64;
    let place: HashMap<Uuid, usize> = page.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut items = listing::eager(Item::query().filter(Item::id.is_in(&page)), &shape, &user).get().await?;
    items.sort_by_key(|e| place[&e.id]);
    let view = listing::view(&mut items, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: items.into_iter().map(ItemResource).collect(), total_record_count, start_index: start as u64, owner_id: None }))
}

/// The types of the libraries' kinds, joined: a movies library gives Movie, a shows library Episode, and others the
/// mixed set, unioned over the libraries since Jellyfin lists each library by its own kind.
fn default_types(kinds: &[String]) -> String {
    let mut types: Vec<&str> = Vec::new();
    for kind in kinds {
        let own: &[&str] = match kind.as_str() {
            "movies" => &["Movie"],
            "tvshows" => &["Episode"],
            "music" => &["Audio"],
            _ => &["Movie", "Episode", "Video", "MusicVideo", "Trailer"],
        };
        for &t in own {
            if !types.contains(&t) {
                types.push(t);
            }
        }
    }
    if types.is_empty() { "Movie,Episode,Video,MusicVideo,Trailer".into() } else { types.join(",") }
}

