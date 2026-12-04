use std::collections::{HashMap, HashSet};

use laravel::db::{self, col};
use laravel::str::Uuid;
use laravel::model::ModelList;
use serde::Serialize;

use crate::jellyfin::resources::{self, ItemResource, MediaSourceResource, ParentTags, UserDataResource, parent_tags};
use crate::jellyfin::shape::Shape;
use crate::models::{Item, Library, User, UserItem};

/// Jellyfin's paged list: `{Items, TotalRecordCount, StartIndex}`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Page {
    pub items: Vec<ItemResource>,
    pub total_record_count: u64,
    pub start_index: u64,
}

/// Item resources with the properties `shape` asks for: user data, series, seasons and child counts, in a few queries.
pub async fn resources(items: &[Item], user: &User, server_id: &str, shape: &Shape) -> laravel::Result<Vec<ItemResource>> {
    resources_with(items, user, server_id, shape, |_| false).await
}

/// `resources`, with `CanDelete` decided per item by `can_delete`.
pub async fn resources_with(items: &[Item], user: &User, server_id: &str, shape: &Shape, can_delete: impl Fn(&Item) -> bool) -> laravel::Result<Vec<ItemResource>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    // Genres and people sit in their own tables: one query loads them for the items that lack them.
    let (genres, people) = (shape.has("Genres"), shape.has("People"));
    let mut reloaded: Vec<Item>;
    let items = if (genres && items.iter().any(|i| i.genres.try_loaded().is_none())) || (people && items.iter().any(|i| i.people.try_loaded().is_none())) {
        reloaded = items.to_vec();
        if genres {
            reloaded.load_missing(Item::genres).await?;
        }
        if people {
            reloaded.load_missing(Item::people).await?;
        }
        reloaded.as_slice()
    } else {
        items
    };
    let ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
    let mut related_ids: Vec<Uuid> = items.iter().flat_map(|i| [i.series_id, i.owner_id, i.parent_id.filter(|_| matches!(i.kind.as_str(), "Episode" | "Audio"))]).flatten().collect();
    // Every episode names its series and season: 2236 parameters for 24 rows on a long show.
    related_ids.sort_unstable();
    related_ids.dedup();
    let data: HashMap<Uuid, UserItem> = if shape.user_data() { user_data(user, &ids).await? } else { HashMap::new() };
    // A season listed with its series, or ancestors, already hold the rows they name.
    let listed: HashSet<Uuid> = ids.iter().copied().collect();
    let (known, missing): (Vec<Uuid>, Vec<Uuid>) = related_ids.into_iter().partition(|id| listed.contains(id));
    let mut related: HashMap<Uuid, Item> = if missing.is_empty() {
        HashMap::new()
    } else {
        Item::query().filter(Item::id.is_in(&missing)).get().await?.into_iter().map(|s| (s.id, s)).collect()
    };
    related.extend(items.iter().filter(|i| known.binary_search(&i.id).is_ok()).map(|i| (i.id, i.clone())));
    // The image tags of each series and album, once for every item that shows them.
    let tags: HashMap<Uuid, ParentTags> = related.iter().map(|(id, parent)| (*id, parent_tags(parent, shape))).collect();
    // The music artists named on the items and their albums, with their ids; one query for the list.
    let mut names: Vec<String> = items.iter().chain(related.values()).flat_map(|i| i.artists.iter().flat_map(|a| a.iter())).cloned().collect();
    names.sort_unstable();
    names.dedup();
    let artists: HashMap<String, Uuid> = if names.is_empty() {
        HashMap::new()
    } else {
        Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.is_in(names)).get().await?.into_iter().map(|a| (a.name, a.id)).collect()
    };
    // Only folders get a child count: a long show's episodes made two queries of 1118 parameters that found nothing.
    let leaf = |item: &Item| matches!(item.kind.as_str(), "Movie" | "Episode" | "Audio" | "Video" | "Trailer");
    let folders: Vec<Uuid> = items.iter().filter(|i| !leaf(i)).map(|i| i.id).collect();
    let counts: HashMap<Uuid, u64> = if folders.is_empty() || !(shape.has("ChildCount") || shape.has("RecursiveItemCount")) {
        HashMap::new()
    } else {
        child_counts(&folders, items.iter().any(|i| i.kind == "BoxSet")).await?
    };
    let episodes = if shape.user_data() || shape.has("RecursiveItemCount") { episode_counts(items, user).await? } else { HashMap::new() };
    let culture = if shape.has("MediaStreams") { resources::server_culture().await? } else { String::new() };
    let mut sources = if shape.has("MediaSources") { media_sources(items).await? } else { HashMap::new() };
    if !sources.is_empty() {
        // The default tracks need each video's user data: lists without UserData load it for the page's videos only.
        let videos: Vec<Uuid> = sources.keys().copied().collect();
        let loaded = if shape.user_data() { HashMap::new() } else { user_data(user, &videos).await? };
        let config = user.configuration.clone().unwrap_or_default();
        for item in items {
            if let Some(list) = sources.get_mut(&item.id) {
                let data = if shape.user_data() { data.get(&item.id) } else { loaded.get(&item.id) };
                crate::jellyfin::tracks::with(item, &config, data, item.series_id.or(item.owner_id).and_then(|id| related.get(&id)), list);
            }
        }
    }
    // What sits at a library's top has its physical folder for parent, as Jellyfin's: one query reads the paths.
    let tops = shape.has("ParentId") && items.iter().any(|i| i.parent_id.is_none() && i.library_id.is_some() && i.path.is_some());
    let libraries = if tops { Library::query().get().await? } else { Vec::new() };
    let added = if shape.has("DateLastMediaAdded") { last_added(items).await? } else { HashMap::new() };
    let extras = if shape.has("SpecialFeatureCount") || shape.has("LocalTrailerCount") { extra_counts(&ids).await? } else { HashMap::new() };
    Ok(items
        .iter()
        .map(|item| {
            let children = (!leaf(item) && shape.has("ChildCount")).then(|| counts.get(&item.id).copied().unwrap_or(0));
            let mut resource = ItemResource::new(item, data.get(&item.id), &related, &tags, &artists, children, server_id, shape);
            resource.can_delete = shape.has("CanDelete").then(|| can_delete(item));
            resource.media_sources = sources.remove(&item.id);
            if shape.has("Chapters") {
                resource.chapters = Some(item.media.as_ref().map_or_else(Vec::new, |m| resources::chapters(m)));
            }
            if let (true, Some(media)) = (shape.has("MediaStreams"), item.media.as_ref()) {
                // The item's own source, whose streams carry the user's subtitle scores.
                let own = resource.media_sources.iter().flatten().find(|s| s.id == item.id.simple().to_string());
                resource.media_streams = Some(own.map_or_else(|| resources::media_streams(media, &culture), |s| s.media_streams.clone()));
            }
            // Jellyfin dates only a series' newest episode; its other folders keep the never-set date.
            if !leaf(item) && shape.has("DateLastMediaAdded") {
                resource.date_last_media_added = Some(added.get(&item.id).map_or_else(|| resources::NEVER.to_owned(), ToString::to_string));
            }
            if item.parent_id.is_none() && resource.parent_id.is_some() {
                resource.parent_id = physical_parent(item, &libraries).or(resource.parent_id);
            }
            if let Some(&(special, trailers)) = extras.get(&item.id) {
                resource.special_feature_count = resource.special_feature_count.map(|_| special);
                resource.local_trailer_count = resource.local_trailer_count.map(|_| trailers);
            }
            if let Some(&(total, unplayed)) = episodes.get(&item.id) {
                if shape.has("RecursiveItemCount") {
                    resource.recursive_item_count = Some(total);
                }
                if let Some(ud) = resource.user_data.as_mut() {
                    fill_progress(ud, total, unplayed);
                }
            }
            resource
        })
        .collect())
}

/// The newest episode's creation date of each listed series, in one grouped query.
async fn last_added(items: &[Item]) -> laravel::Result<HashMap<Uuid, laravel::time::Timestamp>> {
    let series: Vec<Uuid> = items.iter().filter(|i| i.kind == "Series").map(|i| i.id).collect();
    if series.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db::table("items").filter(col("series_id").is_in(&series) & col("kind").eq("Episode"))
        .group_by(["series_id"]).select(("series_id", col("created_at").max().alias("added")))
        .get::<(Uuid, laravel::time::Timestamp)>().await?;
    Ok(rows.into_iter().collect())
}

/// The physical folder of the library path `item` lies under.
fn physical_parent(item: &Item, libraries: &[Library]) -> Option<Uuid> {
    let (library, path) = (item.library_id?, item.path.as_deref()?);
    let under = |root: &&String| path.strip_prefix(root.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'));
    libraries.iter().find(|l| l.id == library)?.paths.iter().find(under).map(|root| crate::jellyfin::name_id::folder_id(root))
}

/// The user's data on these items, in one query.
async fn user_data(user: &User, ids: &[Uuid]) -> laravel::Result<HashMap<Uuid, UserItem>> {
    Ok(UserItem::query()
        .filter(UserItem::user_id.eq(user.id))
        // A long list is a bigger IN than the user's whole history, and past 32766 ids SQLite refuses it.
        .when(ids.len() <= 1000, |q| q.filter(UserItem::item_id.is_in(ids)))
        .get()
        .await?
        .into_iter()
        .map(|d| (d.item_id, d))
        .collect())
}

/// The special features and local trailers of each item, as Jellyfin's `SpecialFeatureCount` and `LocalTrailerCount`.
async fn extra_counts(ids: &[Uuid]) -> laravel::Result<HashMap<Uuid, (u8, u8)>> {
    // Extras are few: past 1000 ids every one is read rather than an IN SQLite may refuse.
    let extras = Item::query().filter(Item::owner_id.is_not_null()).when(ids.len() <= 1000, |q| q.filter(Item::owner_id.is_in(ids))).get().await?;
    let mut counts: HashMap<Uuid, (u8, u8)> = HashMap::new();
    for extra in extras {
        let (Some(owner), Some(kind)) = (extra.owner_id, extra.extra_type.as_deref()) else { continue };
        let entry = counts.entry(owner).or_default();
        if kind == "Trailer" {
            entry.1 = entry.1.saturating_add(1);
        } else if crate::scan::extras::DISPLAYED.contains(&kind) {
            entry.0 = entry.0.saturating_add(1);
        }
    }
    Ok(counts)
}

/// Every version of each item that has media, as `versions::of` orders them; one query for the alternates of the page.
async fn media_sources(items: &[Item]) -> laravel::Result<HashMap<Uuid, Vec<MediaSourceResource>>> {
    let ids: Vec<Uuid> = items.iter().filter(|i| i.media.is_some()).map(|i| i.id).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    // Jellyfin labels the streams in the server's UI culture.
    let culture = resources::server_culture().await?;
    let mut sources: HashMap<Uuid, Vec<MediaSourceResource>> = items.iter().filter(|i| i.media.is_some()).map(|i| (i.id, vec![resources::dto_media_source(i, &culture)])).collect();
    for version in Item::query().filter(Item::primary_version_id.is_in(&ids)).order_by(Item::name).get().await? {
        if let Some(list) = version.primary_version_id.and_then(|id| sources.get_mut(&id)) {
            list.push(resources::dto_media_source(&version, &culture));
        }
    }
    Ok(sources)
}

/// The rows matching `base`: a page shorter than its limit already gives it, so only a full one is counted.
pub async fn total<M>(base: &db::Builder<M>, start: u64, limit: Option<u64>, found: usize) -> laravel::Result<u64> {
    let found = found as u64;
    if limit.is_none_or(|limit| found < limit) && (found > 0 || start == 0) {
        return Ok(start + found);
    }
    Ok(base.count().await?)
}

/// `total`, or the end of the page when the client does not ask for the count (`EnableTotalRecordCount=false`).
pub async fn total_for<M>(shape: &Shape, base: &db::Builder<M>, start: u64, limit: Option<u64>, found: usize) -> laravel::Result<u64> {
    if shape.total() { total(base, start, limit, found).await } else { Ok(start + found as u64) }
}

/// The children of each folder and the members of each collection, by id; the model query has no group_by or aggregate select.
/// Only a box set has members, so the collection query runs when `boxsets` says the page holds one.
async fn child_counts(folders: &[Uuid], boxsets: bool) -> laravel::Result<HashMap<Uuid, u64>> {
    let mut counts: HashMap<Uuid, u64> = db::table("items")
        .select(("parent_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_in(folders))
        .group_by(["parent_id"])
        .get::<ChildCount>()
        .await?
        .into_iter()
        .map(|c| (c.parent_id, c.children as u64))
        .collect();
    if boxsets {
        counts.extend(
            db::table("collection_item")
                .select(("collection_id", col("*").count().alias("children")))
                .filter(col("collection_id").is_in(folders))
                .group_by(["collection_id"])
                .get::<MemberCount>()
                .await?
                .into_iter()
                .map(|c| (c.collection_id, c.children as u64)),
        );
    }
    Ok(counts)
}

/// For each series and season: (episodes, episodes the user has not played), in one query.
/// What Jellyfin's folders add to user data: the episodes left and the share played.
pub fn fill_progress(ud: &mut UserDataResource, total: u64, unplayed: u64) {
    ud.unplayed_item_count = Some(unplayed);
    // Jellyfin 12.4: an empty folder has no percentage and counts as played.
    ud.played_percentage = (total > 0).then(|| (total - unplayed) as f64 * 100.0 / total as f64);
    ud.played |= total == 0;
}

/// The user data of one series or season with its episode counts, as the user-data routes return it.
pub async fn folder_data(ud: &mut UserDataResource, item: &Item, user: &User) -> laravel::Result<()> {
    if let Some(&(total, unplayed)) = episode_counts(std::slice::from_ref(item), user).await?.get(&item.id) {
        fill_progress(ud, total, unplayed);
    }
    Ok(())
}

async fn episode_counts(items: &[Item], user: &User) -> laravel::Result<HashMap<Uuid, (u64, u64)>> {
    let of = |kind: &str| items.iter().filter(|i| i.kind == kind).map(|i| i.id).collect::<Vec<Uuid>>();
    let (series, seasons) = (of("Series"), of("Season"));
    if series.is_empty() && seasons.is_empty() {
        return Ok(HashMap::new());
    }
    // A series is only ever an episode's series_id and a season its parent_id. Split, SQLite seeks instead of scanning every
    // episode (x2.8 on a season list); Postgres' generic plan for one series then also scans every episode (x0.25), so it keeps both lists.
    let parents = match (db::default_connection()?.driver() == db::Driver::Sqlite, series.is_empty(), seasons.is_empty()) {
        (true, false, true) => col("items.series_id").is_in(&series),
        (true, true, false) => col("items.parent_id").is_in(&seasons),
        (true, ..) => col("items.series_id").is_in(&series) | col("items.parent_id").is_in(&seasons),
        _ => {
            let all: Vec<Uuid> = series.iter().chain(&seasons).copied().collect();
            col("items.series_id").is_in(&all) | col("items.parent_id").is_in(&all)
        }
    };
    let rows = db::table("items")
        .left_join("user_item", col("user_item.item_id").eq(col("items.id")) & col("user_item.user_id").eq(user.id) & col("user_item.played").eq(true))
        .select(("items.series_id", "items.parent_id", col("*").count().alias("total"), col("user_item.item_id").count().alias("played")))
        .filter(col("items.kind").eq("Episode") & parents)
        .group_by(["items.series_id", "items.parent_id"])
        .get::<EpisodeCount>()
        .await?;
    let mut out: HashMap<Uuid, (u64, u64)> = series.iter().chain(&seasons).map(|id| (*id, (0, 0))).collect();
    for row in &rows {
        // An episode filed directly under its series names it twice.
        for folder in [row.series_id, row.parent_id.filter(|p| Some(*p) != row.series_id)].into_iter().flatten() {
            if let Some(count) = out.get_mut(&folder) {
                count.0 += row.total as u64;
                count.1 += (row.total - row.played) as u64;
            }
        }
    }
    Ok(out)
}

#[derive(db::FromRow)]
struct EpisodeCount {
    series_id: Option<Uuid>,
    parent_id: Option<Uuid>,
    total: i64,
    played: i64,
}

#[derive(db::FromRow)]
struct MemberCount {
    collection_id: Uuid,
    children: i64,
}

#[derive(db::FromRow)]
struct ChildCount {
    parent_id: Uuid,
    children: i64,
}
