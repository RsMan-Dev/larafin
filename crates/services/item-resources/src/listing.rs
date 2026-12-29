//! The pages of items: a listing's relations and counts, loaded once per page, and the totals a response writes.

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use crate::item_attributes::{ItemView, episode_progress};
use crate::resources::UserDataResource;
use crate::shape::Shape;
use larafin_db::{Item, Library, User, UserItem};

/// Jellyfin's paged list: `{Items, TotalRecordCount, StartIndex}`.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(rename = "{T}Page")]
pub struct Page<T = Item> {
    pub items: Vec<T>,
    pub total_record_count: u64,
    pub start_index: u64,
    /// Only the theme lists carry their owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
}

impl<T> Page<T> {
    /// The same page with each item turned into another type, as a response wraps its models in their resources.
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Page<U> {
        Page { items: self.items.into_iter().map(f).collect(), total_record_count: self.total_record_count, start_index: self.start_index, owner_id: self.owner_id }
    }
}

/// Loads on `items` the relations and counts that `shape` shows, in one query each for the page, and returns the view
/// their JSON is written with (`view.scope`).
pub async fn view(items: &mut [Item], user: &User, server_id: &str, shape: Shape) -> laravel::Result<ItemView> {
    // The recordings are asked for at the same time as the relations: their query does not depend on them.
    let files: Vec<(Uuid, String)> = if items.iter().any(|i| matches!(i.kind.as_str(), "Episode" | "Movie" | "Video")) {
        items.iter().filter_map(|i| Some((i.id, i.path.clone()?))).collect()
    } else {
        Vec::new()
    };
    let (live, mut view) = tokio::try_join!(async { if files.is_empty() { Ok(Default::default()) } else { crate::recordings::active(&files).await } }, load(items, user, server_id, shape))?;
    view.live = live;
    Ok(view)
}

/// `query` with the relations `shape` shows whatever the items are, read in the same round as the items; `view`
/// then only loads what depends on the items found.
pub fn eager(query: db::Builder<Item>, shape: &Shape, user: &User) -> db::Builder<Item> {
    relations(query.with((Item::series, Item::parent)), shape, user)
}

/// `eager` for seasons: their parent is their series, which is read once and not again by `view`.
pub fn eager_series(query: db::Builder<Item>, shape: &Shape, user: &User) -> db::Builder<Item> {
    relations(query.with(Item::series), shape, user)
}

pub(crate) fn relations(mut query: db::Builder<Item>, shape: &Shape, user: &User) -> db::Builder<Item> {
    if shape.has("Genres") {
        query = query.with(Item::genres);
    }
    if shape.has("People") {
        query = query.with(Item::people);
    }
    if wants_media(shape) {
        query = query.with(Item::media);
    }
    if wants_user_data(shape) {
        let uid = user.id;
        query = query.with(Item::user_data.query(move |q| q.filter(UserItem::user_id.eq(uid))));
    }
    if wants_versions(shape) {
        // MediaSourceCount needs the versions' number only; their media is read for the sources and the trickplay.
        let media = shape.has("MediaSources") || shape.has("Trickplay");
        query = query.with(Item::versions.query(move |q| if media { q.with(Item::media).order_by(Item::name) } else { q.order_by(Item::name) }));
    }
    if wants_extras(shape) {
        query = query.with(Item::extras);
    }
    query
}

// Media documents only for the fields that show more of them than the item's own columns.
pub(crate) fn wants_media(shape: &Shape) -> bool {
    ["MediaSources", "MediaStreams", "Chapters", "Width", "Height", "IsHD", "Trickplay"].iter().any(|f| shape.has(f))
}

// The default tracks of the sources need the user's data even when it is not shown.
pub(crate) fn wants_user_data(shape: &Shape) -> bool {
    shape.user_data() || shape.has("MediaSources")
}

// Trickplay is keyed by source too, so it needs the versions.
pub(crate) fn wants_versions(shape: &Shape) -> bool {
    shape.has("MediaSources") || shape.has("Trickplay") || shape.has("MediaSourceCount")
}

pub(crate) fn wants_extras(shape: &Shape) -> bool {
    shape.has("SpecialFeatureCount") || shape.has("LocalTrailerCount")
}

pub(crate) async fn load(items: &mut [Item], user: &User, server_id: &str, shape: Shape) -> laravel::Result<ItemView> {
    let mut view = ItemView { server_id: server_id.to_owned(), config: user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default(), admin: user.is_admin, ..ItemView::default() };
    if items.is_empty() {
        view.shape = shape;
        return Ok(view);
    }
    let kinds: std::collections::HashSet<String> = items.iter().map(|i| i.kind.clone()).collect();
    let any = |kind: &str| kinds.contains(kind);
    if shape.has("ExternalUrls") {
        view.external_ids = laravel::resolve::<dyn crate::external_ids::ExternalIds>().await?.declared();
    }
    let sources = shape.has("MediaSources");
    // The relations that need only the items' columns, all read in one round.
    let mut wanted = relations(Item::query(), &shape, user).with(Item::series);
    // An episode's series and season, a track's album, a photo's album: the parent only where one of them shows it.
    if any("Episode") || any("Audio") || any("Photo") {
        wanted = wanted.with(Item::parent);
    }
    if shape.has("ParentId") && items.iter().any(|i| i.parent_id.is_none() && i.library_id.is_some() && i.path.is_some()) {
        wanted = wanted.with(Item::library);
    }
    items.load_missing(wanted).await?;
    if wants_versions(&shape) && items.iter().any(|i| i.owner_id.is_some()) {
        items.load_missing(Item::owner).await?;
    }
    if sources || shape.has("MediaStreams") {
        view.culture = laravel::resolve::<larafin_preferences::Preferences>().await?.ui_culture().await?;
    }
    // The counts read their rows, not the relations above, so they share one round with the latest media date.
    let uid = user.id;
    let mut counts = Item::query();
    if shape.has("ChildCount") && items.iter().any(|i| !i.leaf()) {
        counts = counts.with_count(Item::children);
        if any("BoxSet") {
            counts = counts.with_count(Item::members);
        }
    }
    if shape.user_data() || shape.has("RecursiveItemCount") {
        let played = move |q: db::Builder<Item>| q.has_where(Item::user_data, UserItem::user_id.eq(uid) & UserItem::played.eq(true));
        if any("Series") {
            counts = counts.with_count((Item::episodes, Item::played_episodes.query(played)));
        }
        if any("Season") {
            counts = counts.with_count((Item::season_episodes, Item::played_children.query(played)));
        }
        view.counted = true;
    }
    if shape.has("DateLastMediaAdded") && any("Series") {
        counts = counts.with_max(Item::episodes, Item::created_at);
    }
    items.load_count(counts).await?;
    // The music artists named on the items and their albums, with their ids; one query for the page.
    let mut names: Vec<String> = items.iter().flat_map(|i| std::iter::once(i).chain(i.parent.try_loaded().and_then(Option::as_ref))).flat_map(crate::resources::artist_names).cloned().collect();
    names.sort_unstable();
    names.dedup();
    if !names.is_empty() {
        view.artists = Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.is_in(names)).get().await?.into_iter().map(|a| (a.name, a.id)).collect();
    }
    view.shape = shape;
    Ok(view)
}

/// The physical folder of the library path `item` lies under.
pub(crate) fn physical_parent(item: &Item, libraries: &[Library]) -> Option<Uuid> {
    let (library, path) = (item.library_id?, item.path.as_deref()?);
    let under = |root: &&String| path.strip_prefix(root.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'));
    libraries.iter().find(|l| l.id == library)?.paths.iter().find(under).map(|root| larafin_db::name_id::folder_id(root))
}

/// The rows matching `base`: a page shorter than its limit already gives it, so only a full one is counted.
pub async fn total<M>(base: &db::Builder<M>, start: u64, limit: Option<u64>, found: usize) -> laravel::Result<u64> {
    let found = found as u64;
    if limit.is_none_or(|limit| found < limit) && (found > 0 || start == 0) {
        return Ok(start + found);
    }
    base.count().await
}

/// `total`, or the end of the page when the client does not ask for the count (`EnableTotalRecordCount=false`).
pub async fn total_for<M>(shape: &Shape, base: &db::Builder<M>, start: u64, limit: Option<u64>, found: usize) -> laravel::Result<u64> {
    if shape.total() { total(base, start, limit, found).await } else { Ok(start + found as u64) }
}

/// What Jellyfin's folders add to user data: the episodes left and the share played.
pub(crate) fn fill_progress(ud: &mut UserDataResource, total: u64, unplayed: u64) {
    ud.unplayed_item_count = Some(unplayed);
    // Jellyfin 12.4: an empty folder has no percentage and counts as played.
    ud.played_percentage = (total > 0).then(|| (total - unplayed) as f64 * 100.0 / total as f64);
    ud.played |= total == 0;
}

/// The user data of one series or season with its episode counts, as the user-data routes return it.
pub async fn folder_data(ud: &mut UserDataResource, item: &Item, user: &User) -> laravel::Result<()> {
    let mut items = [item.clone()];
    let view = view(&mut items, user, "", Shape::default()).await?;
    let [item] = &items;
    if let Some((total, played)) = episode_progress(item, &view) {
        fill_progress(ud, total, total - played);
    }
    Ok(())
}
