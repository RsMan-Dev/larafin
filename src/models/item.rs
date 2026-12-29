use super::item_languages::{add_languages, refresh_languages};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use laravel::config::app::App;
use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, values};

use laravel::event::{Event, listener};
use laravel::model::{BelongsTo, BelongsToMany, HasMany, HasOne, Changes, Draft, Hooks, Model, Updated, create, join_row, model, update};
use laravel::search::__Declared;
use crate::prelude::*;
use laravel::storage;
use laravel::str::{Str, Uuid};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::jellyfin::api::localization::{rating_country, rating_score};
use crate::models::search_document::ItemDocument;
use crate::models::{Document, Genre, Image, LazyJson, Library, Media, Person, PlaylistEntry, Stored, UserItem};

#[larafin_macros::extend_serialize]
#[model(searchable(document = ItemDocument), hooks)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    #[serde(skip_serializing)]
    pub id: Uuid,
    #[serde(skip)]
    pub library_id: Option<Uuid>,
    #[serde(skip)]
    pub parent_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::models::wire::opt_id")]
    pub series_id: Option<Uuid>,
    #[serde(rename = "Type", skip_serializing)]
    pub kind: String,
    #[serde(skip_serializing)]
    pub name: String,
    /// `name` as `search_key` cleans it, kept by the hooks: what a search term is matched against.
    #[default]
    #[serde(skip)]
    pub search_name: String,
    #[serde(skip)]
    pub sort_name: String,
    #[serde(skip)]
    pub original_title: Option<String>,
    #[serde(skip)]
    pub original_language: Option<String>,
    #[serde(skip)]
    pub overview: Option<String>,
    #[serde(skip)]
    pub tagline: Option<String>,
    #[serde(skip)]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "ProductionYear")]
    pub year: Option<i32>,
    #[serde(skip_serializing)]
    pub premiere_date: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::models::wire::day")]
    pub end_date: Option<Date>,
    #[serde(skip)]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_number: Option<i32>,
    /// The last episode of a file holding several (`S01E01-E02`), above `index_number`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_number_end: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_order: Option<String>,
    pub parent_index_number: Option<i32>,
    #[serde(skip)]
    pub runtime_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::models::wire::opt_f32")]
    pub community_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::models::wire::opt_f32")]
    pub critic_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_rating: Option<String>,
    #[serde(skip)]
    pub size: Option<i64>,
    #[serde(skip)]
    pub studios: Option<LazyJson<Vec<String>>>,
    /// TMDB's alternative and translated titles, kept by `apply_details`: what a search term is matched against too.
    #[serde(skip)]
    pub alternative_titles: Option<LazyJson<Vec<String>>>,
    #[serde(skip)]
    pub tags: Option<LazyJson<Vec<String>>>,
    /// `tags` through `search_key`, kept by the hooks: what blocked and allowed tags are matched against.
    #[serde(skip)]
    pub clean_tags: Option<LazyJson<Vec<String>>>,
    /// The rating and clean tags an item inherits from its parent and series, kept by the hooks: what the access rules read.
    #[serde(skip)]
    pub inherited_rating_value: Option<i32>,
    #[serde(skip)]
    pub inherited_rating_sub_value: Option<i32>,
    #[serde(skip)]
    pub inherited_tags: Option<LazyJson<Vec<String>>>,
    /// A BoxSet's or playlist's least member rating, and its members' libraries, kept by the membership writes: what the access rules read.
    #[serde(skip)]
    pub members_rating_value: Option<i32>,
    #[serde(skip)]
    pub members_rating_sub_value: Option<i32>,
    #[serde(skip)]
    pub member_library_ids: Option<LazyJson<Vec<String>>>,
    /// The audio and subtitle languages of the item's own tracks and of what it contains, kept by the hooks: what the language filters read.
    #[serde(skip)]
    pub audio_languages: Option<LazyJson<Vec<String>>>,
    #[serde(skip)]
    pub subtitle_languages: Option<LazyJson<Vec<String>>>,
    #[serde(skip)]
    pub contained_audio_languages: Option<LazyJson<Vec<String>>>,
    #[serde(skip)]
    pub contained_subtitle_languages: Option<LazyJson<Vec<String>>>,
    #[serde(skip)]
    pub provider_ids: Option<LazyJson<BTreeMap<String, String>>>,
    /// Jellyfin's `IsLocked`: no provider rewrites the item, nor its children.
    #[default]
    #[serde(skip)]
    pub lock_data: bool,
    /// Jellyfin's `LockedFields`: the metadata fields no provider rewrites.
    #[serde(skip)]
    pub locked_fields: Option<LazyJson<Vec<String>>>,
    /// When the item was last refreshed or identified; null until then. `AutomaticRefreshIntervalDays` reads it.
    #[serde(skip)]
    pub refreshed_at: Option<Timestamp>,
    /// Jellyfin's `RemoteTrailers` of a movie or series, kept by the import; null when there are none.
    #[default]
    #[serde(skip)]
    pub remote_trailers: Option<LazyJson<Vec<Trailer>>>,
    /// A photo's EXIF facts, kept by the scan; null when the file has none.
    #[default]
    #[serde(skip)]
    pub photo: Option<LazyJson<PhotoInfo>>,
    #[serde(skip)]
    pub images: Option<LazyJson<Vec<Image>>>,
    /// The document holding the probe's `Media`, read through `media`.
    #[serde(skip)]
    pub media_id: Option<i64>,
    /// `media`'s format, else its container, kept by `save_media` with the columns below for lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip)]
    #[default]
    pub has_subtitles: bool,
    #[serde(skip)]
    #[default]
    pub has_lyrics: bool,
    /// The files of a multi-part item, 1 for a single file.
    #[serde(skip)]
    pub part_count: Option<i32>,
    /// The first video stream's frame, which the resolution filters read.
    #[serde(skip)]
    pub width: Option<i32>,
    #[serde(skip)]
    pub height: Option<i32>,
    /// The probe's exact duration, which `RunTimeTicks` prefers to `runtime_seconds`.
    #[serde(skip)]
    pub duration_ticks: Option<i64>,
    /// An episode's place in its series' episode listing, and in aired order, kept by `episode_order::rebuild`.
    #[default]
    #[serde(skip)]
    pub listing_position: Option<i32>,
    #[default]
    #[serde(skip)]
    pub aired_position: Option<i32>,
    /// An episode's NFO `airsbefore_season`, `airsafter_season` and `airsbefore_episode`: where a special airs.
    #[default]
    #[serde(skip)]
    pub airs_before_season: Option<i32>,
    #[default]
    #[serde(skip)]
    pub airs_after_season: Option<i32>,
    #[default]
    #[serde(skip)]
    pub airs_before_episode: Option<i32>,
    #[serde(skip)]
    pub created_at: Timestamp,
    #[serde(skip)]
    pub updated_at: Timestamp,
    /// A playlist anyone may read, not only those it is shared with.
    #[default]
    #[serde(skip)]
    pub open_access: bool,
    /// Set on the other files of a movie merged with it (`POST /Videos/MergeVersions`).
    #[default]
    #[serde(skip)]
    pub primary_version_id: Option<Uuid>,
    /// The artists of a track, or of an album (music libraries only).
    #[default]
    #[serde(skip)]
    pub artists: Option<LazyJson<Vec<String>>>,
    /// An album's own artists (its `AlbumArtist`), where `artists` is the union of its tracks'.
    #[default]
    #[serde(skip)]
    pub album_artist_list: Option<LazyJson<Vec<String>>>,
    /// A track's or an album's ReplayGain in dB (`REPLAYGAIN_TRACK_GAIN`, `REPLAYGAIN_ALBUM_GAIN`).
    #[default]
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::models::wire::opt_f32")]
    pub normalization_gain: Option<f64>,
    /// A music video's album, from its NFO or its tags; the `Album` of Jellyfin's items.
    #[default]
    #[serde(skip)]
    pub album: Option<String>,
    /// The movie, episode or series an extra (trailer, featurette…) belongs to; extras stay out of listings.
    #[default]
    #[serde(skip)]
    pub owner_id: Option<Uuid>,
    /// Jellyfin's `ExtraType` of an extra: `Trailer`, `Featurette`, `Unknown`…
    #[default]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_type: Option<String>,

    #[belongs_to]
    #[serde(skip)]
    pub library: BelongsTo<Option<Library>>,
    /// Only the routes of one item load it (`.with(Item::media)`); lists read the columns kept from it.
    #[belongs_to]
    #[serde(skip)]
    pub media: BelongsTo<Option<Document>>,
    #[belongs_to_many]
    #[serde(skip)]
    pub genres: BelongsToMany<Genre, ItemGenre>,
    #[belongs_to_many]
    #[serde(skip)]
    pub people: BelongsToMany<Person, ItemPerson>,
    /// A BoxSet's movies.
    #[belongs_to_many(table = "collection_item", foreign_join_key = "collection_id", related_join_key = "item_id")]
    #[serde(skip)]
    pub members: BelongsToMany<Item>,
    /// The BoxSets an item is a member of, read by the search document.
    #[belongs_to_many(table = "collection_item", foreign_join_key = "item_id", related_join_key = "collection_id")]
    #[serde(skip)]
    pub collections: BelongsToMany<Item>,
    /// The users' rows of an item, read by the search document: played, favorite and resumable.
    #[has_many(foreign_key = "item_id")]
    #[serde(skip)]
    pub user_items: HasMany<UserItem>,
    /// The playlists' entries of an item, read by the search document.
    #[has_many(foreign_key = "item_id")]
    #[serde(skip)]
    pub playlist_entries: HasMany<PlaylistEntry>,
    #[belongs_to]
    #[serde(skip)]
    pub series: BelongsTo<Option<Item>>,
    /// An episode's season, a track's album.
    #[belongs_to]
    #[serde(skip)]
    pub parent: BelongsTo<Option<Item>>,
    /// One user's data, loaded constrained to that user.
    #[has_one]
    #[serde(skip)]
    pub user_data: HasOne<Option<UserItem>>,
    #[has_many(foreign_key = "primary_version_id")]
    #[serde(skip)]
    pub versions: HasMany<Item>,
    #[has_many(foreign_key = "owner_id")]
    #[serde(skip)]
    pub extras: HasMany<Item>,
    /// An extra's movie or series.
    #[belongs_to]
    #[serde(skip)]
    pub owner: BelongsTo<Option<Item>>,
    /// Counted for `ChildCount`; a season's are its episodes.
    #[has_many(foreign_key = "parent_id")]
    #[serde(skip)]
    pub children: HasMany<Item>,
    /// A season's episodes, counted for its progress; then again, constrained to those the user played.
    #[has_many(foreign_key = "parent_id", filter = Item::kind.eq("Episode"))]
    #[serde(skip)]
    pub season_episodes: HasMany<Item>,
    #[has_many(foreign_key = "parent_id", filter = Item::kind.eq("Episode"))]
    #[serde(skip)]
    pub played_children: HasMany<Item>,
    /// A series' episodes: counted, and their newest `created_at`.
    #[has_many(foreign_key = "series_id", filter = Item::kind.eq("Episode"))]
    #[serde(skip)]
    pub episodes: HasMany<Item>,
    #[has_many(foreign_key = "series_id", filter = Item::kind.eq("Episode"))]
    #[serde(skip)]
    pub played_episodes: HasMany<Item>,
}

/// A genre's place among its item's genres.
#[join_row(table = "genre_item")]
pub struct ItemGenre {
    #[default]
    pub position: i32,
}

#[join_row]
pub struct ItemPerson {
    pub kind: String,
    pub role: Option<String>,
    #[default]
    pub position: i32,
}

/// A remote trailer as Jellyfin's `RemoteTrailers` holds it: `Url` points to a video site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Trailer {
    pub url: String,
    pub name: Option<String>,
    /// The trailer's ISO 639-1 language as TMDB states it; unset for the NFO trailer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// A photo's EXIF facts as the scan reads them; all unset when the file has none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PhotoInfo {
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub exposure_time: Option<f64>,
    pub focal_length: Option<f64>,
    pub orientation: Option<u16>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub altitude: Option<f64>,
    pub iso_speed_rating: Option<u32>,
}

impl laravel::search::Searchable for Item {
    /// Loads what the search document reads, for syncs, imports and search results.
    fn indexed(query: laravel::db::Builder<Self>) -> laravel::db::Builder<Self> {
        query.with((Item::genres, Item::people, Item::parent, Item::collections, Item::user_items, Item::playlist_entries))
    }

    fn needs_reindex(&self, changes: &Changes<Self>) -> bool {
        // `name` feeds `search_name` in the hooks, which `changes` doesn't record
        changes.columns().any(|column| column == "name" || column == Self::META.key.name() || Self::__FIELDS.iter().any(|field| field.name == column))
    }
}

impl Hooks for Item {
    async fn creating(item: &mut Draft<Self>) -> laravel::Result<()> {
        // Jellyfin's own id for a file or folder, so a switch to Jellyfin and back keeps every link and reading state;
        // a second library over the same file (Jellyfin shares one item) keeps a fresh id.
        if item.get(Item::id).is_none()
            && let (Some(kind), Some(Some(path))) = (item.get(Item::kind), item.get(Item::path))
                && let Some(id) = super::name_id::item_id(kind, path)
                    && !Item::query().filter(Item::id.eq(id)).exists().await? {
                        item.set(Item::id, id);
                    }
        if let Some(key) = item.get(Item::name).map(|name| Item::search_key(name)) {
            item.set(Item::search_name, key);
        }
        if let Some(Some(tags)) = item.get(Item::tags) {
            item.set(Item::clean_tags, Some(Item::clean_tags_of(tags).into()));
        }
        let mut tags = Vec::new();
        if let Some(Some(clean)) = item.get(Item::clean_tags) {
            tags = clean.iter().cloned().collect();
        }
        let link = Link { parent: item.get(Item::parent_id).copied().flatten(), series: item.get(Item::series_id).copied().flatten(), rating: item.get(Item::official_rating).cloned().flatten(), tags };
        let own = link.inherit(&country_for(&link).await?, inherited(link.parent, &HashMap::new()).await?.as_ref(), inherited(link.series, &HashMap::new()).await?.as_ref());
        item.set(Item::inherited_rating_value, own.rating.map(|r| r.0));
        item.set(Item::inherited_rating_sub_value, own.rating.map(|r| r.1));
        item.set(Item::inherited_tags, own.stored_tags());
        Ok(())
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.has(Item::name) {
            self.search_name = Item::search_key(&self.name);
        }
        if changes.has(Item::tags) {
            self.clean_tags = self.tags.as_ref().map(|tags| Item::clean_tags_of(tags).into());
        }
        if changes.has(Item::tags) || changes.has(Item::studios) {
            self.sync_values().await?;
        }
        if changes.has(Item::tags) || changes.has(Item::official_rating) || changes.has(Item::parent_id) || changes.has(Item::series_id) {
            let before = Inherited::of(self);
            let link = Link::of(self);
            let own = link.inherit(&country_for(&link).await?, inherited(link.parent, &HashMap::new()).await?.as_ref(), inherited(link.series, &HashMap::new()).await?.as_ref());
            self.inherited_rating_value = own.rating.map(|r| r.0);
            self.inherited_rating_sub_value = own.rating.map(|r| r.1);
            self.inherited_tags = own.stored_tags();
            if own != before {
                propagate(&mut HashMap::from([(self.id, own)]), vec![self.id]).await?;
            }
        }
        if changes.has(Item::parent_id) || changes.has(Item::series_id) || changes.has(Item::primary_version_id) {
            let old = [*changes.old(Item::parent_id), *changes.old(Item::series_id), *changes.old(Item::primary_version_id)];
            Box::pin(refresh_languages(old.to_vec(), Some(self.id))).await?;
            // The row is written after this hook: its new containers get its languages added, not recomputed from the rows.
            Box::pin(add_languages(self)).await?;
        }
        Ok(())
    }

    /// Its children lose what it gave them, and its containers lose it: its memberships go with its row, after this hook.
    async fn deleting(&self) -> laravel::Result<()> {
        propagate(&mut HashMap::from([(self.id, Inherited::default())]), vec![self.id]).await?;
        Box::pin(refresh_languages(vec![self.parent_id, self.series_id, self.primary_version_id], Some(self.id))).await?;
        Box::pin(write_members(containers_of(vec![self.id]).await?, Some(self.id))).await
    }
}

/// A container's least member rating, and its members' libraries, from each member's `(inherited_rating_value,
/// inherited_rating_sub_value, library_id)`: NULL as soon as a member has no rating, or no library, which always passes.
pub fn member_values(members: &[(Option<i32>, Option<i32>, Option<Uuid>)]) -> (Option<(i32, i32)>, Option<Vec<String>>) {
    if members.is_empty() {
        return (None, None);
    }
    let ratings: Option<Vec<(i32, i32)>> = members.iter().map(|(value, sub, _)| value.map(|value| (value, sub.unwrap_or(0)))).collect();
    let libraries: Option<BTreeSet<String>> = members.iter().map(|(.., library)| library.map(|id| id.simple().to_string())).collect();
    (ratings.and_then(|ratings| ratings.into_iter().min()), libraries.map(|ids| ids.into_iter().collect()))
}

/// Writes the members' values of the BoxSets and playlists `ids`; `leaving` is an item being deleted, still a member until its row goes.
async fn write_members(ids: Vec<Uuid>, leaving: Option<Uuid>) -> laravel::Result<()> {
    for set in Item::query().filter(Item::id.is_in(&ids)).get().await? {
        let mut members: Vec<Uuid> = db::table("collection_item").filter(db::col("collection_id").eq(set.id)).pluck(db::col("item_id")).await?;
        let entries: Vec<Uuid> = db::table("playlist_entries").filter(db::col("playlist_id").eq(set.id)).pluck(db::col("item_id")).await?;
        members.extend(entries);
        members.retain(|member| Some(*member) != leaving);
        let rows = Item::query().filter(Item::id.is_in(&members)).get().await?;
        let values: Vec<_> = rows.iter().map(|m| (m.inherited_rating_value, m.inherited_rating_sub_value, m.library_id)).collect();
        let (rating, libraries) = member_values(&values);
        let libraries: Option<LazyJson<Vec<String>>> = if set.kind == "BoxSet" { libraries.map(|ids| db::Json(ids).into()) } else { None };
        Item::query().filter(Item::id.eq(set.id)).update().members_rating_value(rating.map(|r| r.0)).members_rating_sub_value(rating.map(|r| r.1)).member_library_ids(libraries).await?;
    }
    Item::reindex_after_commit(ids).await
}

/// The BoxSets and playlists holding any of `ids`.
async fn containers_of(ids: Vec<Uuid>) -> laravel::Result<Vec<Uuid>> {
    let mut sets: Vec<Uuid> = db::table("collection_item").filter(db::col("item_id").is_in(&ids)).pluck(db::col("collection_id")).await?;
    let playlists: Vec<Uuid> = db::table("playlist_entries").filter(db::col("item_id").is_in(&ids)).pluck(db::col("playlist_id")).await?;
    sets.extend(playlists);
    sets.sort();
    sets.dedup();
    Ok(sets)
}

/// The containers of an item whose rating or library changed. Runs after the write: `updating` runs before it, so the
/// containers would read the old values.
#[listener]
pub async fn refresh_containers(event: Event<Updated<Item>>) -> laravel::Result<()> {
    if event.changes.has(Item::inherited_rating_value) || event.changes.has(Item::inherited_rating_sub_value) || event.changes.has(Item::library_id) {
        Box::pin(Item::refresh_members(containers_of(vec![event.model.id]).await?)).await?;
    }
    Ok(())
}

/// What an item inherits from its parent and series: the rating's score and sub-score, and the clean tags of all three.
#[derive(Clone, Default, PartialEq)]
pub struct Inherited {
    pub rating: Option<(i32, i32)>,
    pub tags: Vec<String>,
}

impl Inherited {
    fn of(item: &Item) -> Inherited {
        Inherited { rating: item.inherited_rating_value.zip(item.inherited_rating_sub_value), tags: item.inherited_tags.as_deref().cloned().unwrap_or_default() }
    }

    fn stored_tags(&self) -> Option<LazyJson<Vec<String>>> {
        Some(db::Json(self.tags.clone()).into())
    }
}

/// What an item carries itself and where it hangs: the inputs of `Inherited`.
pub struct Link {
    pub parent: Option<Uuid>,
    pub series: Option<Uuid>,
    pub rating: Option<String>,
    pub tags: Vec<String>,
}

impl Link {
    fn of(item: &Item) -> Link {
        Link { parent: item.parent_id, series: item.series_id, rating: item.official_rating.clone(), tags: item.clean_tags.as_deref().cloned().unwrap_or_default() }
    }

    /// The own rating when there is one, else the parent's (Jellyfin's `OfficialRatingForComparison`); the tags of all three.
    pub fn inherit(&self, country: &str, parent: Option<&Inherited>, series: Option<&Inherited>) -> Inherited {
        let rating = match self.rating.as_deref().filter(|r| !r.is_empty()) {
            Some(rating) => rating_score(rating, country).map(|score| score.parts()),
            None => parent.and_then(|p| p.rating),
        };
        let mut tags = self.tags.clone();
        tags.extend(parent.iter().chain(series.iter()).flat_map(|i| i.tags.iter().cloned()));
        tags.sort();
        tags.dedup();
        Inherited { rating, tags }
    }
}

/// Every item's `Inherited`, from the links of all items; a cycle of parents is cut off at a fixed depth.
pub fn inherit_all(links: &HashMap<Uuid, Link>, country: &str) -> HashMap<Uuid, Inherited> {
    let mut memo = HashMap::new();
    for id in links.keys() {
        inherit_of(*id, links, country, &mut memo, 0);
    }
    memo
}

fn inherit_of(id: Uuid, links: &HashMap<Uuid, Link>, country: &str, memo: &mut HashMap<Uuid, Inherited>, depth: u8) -> Option<Inherited> {
    if let Some(done) = memo.get(&id) {
        return Some(done.clone());
    }
    let link = links.get(&id)?;
    if depth > 8 {
        return None;
    }
    let parent = link.parent.and_then(|p| inherit_of(p, links, country, memo, depth + 1));
    let series = link.series.and_then(|s| inherit_of(s, links, country, memo, depth + 1));
    let own = link.inherit(country, parent.as_ref(), series.as_ref());
    memo.insert(id, own.clone());
    Some(own)
}

/// The country a rating is scored in, read only for an item that has one: most writes carry none, and the file is slow to read.
async fn country_for(link: &Link) -> laravel::Result<String> {
    if link.rating.as_deref().is_some_and(|r| !r.is_empty()) { rating_country().await } else { Ok(String::new()) }
}

/// The inherited values of `id`: `known` first, else the stored ones.
async fn inherited(id: Option<Uuid>, known: &HashMap<Uuid, Inherited>) -> laravel::Result<Option<Inherited>> {
    let Some(id) = id else { return Ok(None) };
    if let Some(found) = known.get(&id) {
        return Ok(Some(found.clone()));
    }
    Ok(Item::query().filter(Item::id.eq(id)).first().await?.map(|item| Inherited::of(&item)))
}

/// Writes the new values of the items below `level`, level by level, and below each one that changes; `known` holds the values computed so far.
async fn propagate(known: &mut HashMap<Uuid, Inherited>, mut level: Vec<Uuid>) -> laravel::Result<()> {
    let mut changed = Vec::new();
    while !level.is_empty() {
        let mut next = Vec::new();
        for child in Item::query().filter(Item::parent_id.is_in(&level) | Item::series_id.is_in(&level)).get().await? {
            let link = Link::of(&child);
            let own = link.inherit(&country_for(&link).await?, inherited(link.parent, known).await?.as_ref(), inherited(link.series, known).await?.as_ref());
            if own == Inherited::of(&child) {
                continue;
            }
            Item::query().filter(Item::id.eq(child.id)).update().inherited_rating_value(own.rating.map(|r| r.0)).inherited_rating_sub_value(own.rating.map(|r| r.1)).inherited_tags(own.stored_tags()).await?;
            known.insert(child.id, own);
            next.push(child.id);
        }
        changed.extend(next.iter().copied());
        level = next;
    }
    if !changed.is_empty() {
        Item::reindex_after_commit(changed.clone()).await?;
        Box::pin(Item::refresh_members(containers_of(changed).await?)).await?;
    }
    Ok(())
}

impl Item {
    /// Whether the item has a picture of `kind` that a provider's picture must not replace: a frame of the video does not count.
    pub fn has_picture(&self, kind: &str) -> bool {
        self.images.as_deref().is_some_and(|l| l.iter().any(|i| i.kind == kind && !self.is_frame(i)))
    }

    /// A frame of the video made for want of a picture: marked by `extracted`, or a film's Primary upload saved before the mark
    /// that is the size of the video frame and wider than high (no TMDB poster is).
    pub(crate) fn is_frame(&self, image: &Image) -> bool {
        if image.extracted {
            return true;
        }
        let frame = self.width.zip(self.height).map(|(w, h)| (i64::from(w), i64::from(h)));
        self.kind == "Movie" && image.kind == "Primary" && image.disk == "local" && image.path.starts_with("images/uploads/") && image.width.zip(image.height).is_some_and(|(w, h)| w > h && Some((w, h)) == frame)
    }

    /// Recomputes every item's inherited values and writes the changed ones: the bulk writes skip the hooks, so the import and a change of country call it.
    pub async fn rebuild_inherited() -> laravel::Result<()> {
        let items = Item::query().get().await?;
        let links: HashMap<Uuid, Link> = items.iter().map(|item| (item.id, Link::of(item))).collect();
        let values = inherit_all(&links, &rating_country().await?);
        let mut changed = Vec::new();
        for item in &items {
            let own = values.get(&item.id).cloned().unwrap_or_default();
            if own != Inherited::of(item) {
                Item::query().filter(Item::id.eq(item.id)).update().inherited_rating_value(own.rating.map(|r| r.0)).inherited_rating_sub_value(own.rating.map(|r| r.1)).inherited_tags(own.stored_tags()).await?;
                changed.push(item.id);
            }
        }
        if !changed.is_empty() {
            Item::reindex(changed).await?;
        }
        let containers = items.iter().filter(|item| item.kind == "BoxSet" || item.kind == "Playlist").map(|item| item.id).collect();
        Item::refresh_members(containers).await
    }

    /// Recomputes the members' values of the BoxSets and playlists `ids`, for the writes that skip the model events: bulk inserts, updates and deletes.
    pub async fn refresh_members(ids: Vec<Uuid>) -> laravel::Result<()> {
        write_members(ids, None).await
    }

    /// Syncs the search documents of `ids`, for the writes that skip the model events: bulk inserts, updates and deletes.
    pub async fn reindex(ids: Vec<Uuid>) -> laravel::Result<()> {
        laravel::search::sync(Item::query().filter(Item::id.is_in(ids))).await
    }

    /// `reindex`, once the surrounding transaction commits; at once outside one.
    pub async fn reindex_after_commit(ids: Vec<Uuid>) -> laravel::Result<()> {
        laravel::db::after_commit(move || Item::reindex(ids)).await
    }

    /// The `container`, `has_subtitles`, `part_count` and `duration_ticks` columns of a `media` value.
    pub fn media_columns(media: Option<&Stored>) -> (Option<String>, bool, Option<i32>, Option<i64>) {
        let Some(media) = media else { return (None, false, None, None) };
        let container = media.format.clone().or_else(|| media.container.clone());
        (container, media.streams.iter().any(|s| s.kind == "Subtitle"), Some(media.additional_parts.len() as i32 + 1), media.duration_ticks)
    }

    /// The width and height of the first video stream, `(None, None)` without one.
    pub fn media_frame(media: Option<&Stored>) -> (Option<i32>, Option<i32>) {
        let size = |v: Option<i64>| v.and_then(|v| i32::try_from(v).ok());
        media.and_then(|m| m.streams.iter().find(|s| s.kind == "Video")).map_or((None, None), |s| (size(s.width), size(s.height)))
    }

    /// The probe's media, from the loaded `media` document: reading it unloaded panics, naming the missing `.with`.
    pub fn media_data(&self) -> Option<&Media> {
        (*self.media).as_ref().map(|document| &*document.data)
    }

    /// The stored peak total bitrate in bit/s over a 10, 30 or 60 s window, from the loaded `media`; None when not read yet
    /// (`scan::peaks::peaks_cached` reads and stores it).
    pub fn peak_bitrate(&self, window: u32) -> Option<i64> {
        self.media_data().and_then(|m| m.peak_bitrate(window))
    }

    /// Stores the item's media in its document, and in the item the columns lists read of it.
    pub async fn save_media(&mut self, media: impl Into<Stored>) -> laravel::Result<()> {
        let data = media.into();
        let (container, has_subtitles, part_count, duration_ticks) = Item::media_columns(Some(&data));
        let (width, height) = Item::media_frame(Some(&data));
        let has_lyrics = data.streams.iter().any(|s| s.kind == "Lyric");
        let document = match self.media_id {
            Some(id) => {
                let mut document = Document::find_or_fail(id).await?;
                update!(document { data: data }).await?;
                document
            }
            None => create!(Document { data: data }).await?,
        };
        update!(self { media: &document, container: container, has_subtitles: has_subtitles, part_count: part_count, duration_ticks: duration_ticks, has_lyrics: has_lyrics, width: width, height: height }).await?;
        Box::pin(refresh_languages(vec![Some(self.id)], None)).await?;
        Ok(())
    }

    /// Jellyfin's `GetCleanValue`, which `CleanName` holds: no Latin diacritics, lowercase, anything but letters and digits a
    /// space, spaces collapsed.
    pub fn search_key(text: &str) -> String {
        // One pass, allocating only for non-ASCII characters: searches clean every genre and studio name.
        fn push(key: &mut String, c: char) {
            for l in c.to_lowercase() {
                if l.is_alphanumeric() {
                    key.push(l);
                } else if !key.is_empty() && !key.ends_with(' ') {
                    key.push(' ');
                }
            }
        }
        let mut key = String::with_capacity(text.len());
        for c in text.chars() {
            if c.is_ascii() {
                push(&mut key, c);
            } else {
                Self::remove_diacritics(c.encode_utf8(&mut [0; 4])).chars().for_each(|d| push(&mut key, d));
            }
        }
        if key.ends_with(' ') {
            key.pop();
        }
        key
    }

    /// Jellyfin's `CreateSortName`: lowercase, the dashboard's `SortRemoveWords` dropped, then [`Item::sort_filter`].
    pub fn sort_key(name: &str) -> String {
        let mut key = name.trim().to_lowercase();
        for word in &crate::jellyfin::sorting::rules().sort_remove_words {
            if let Some(rest) = key.strip_prefix(&format!("{word} ")) {
                key = rest.to_owned();
            }
            key = key.replace(&format!(" {word} "), " ");
            if let Some(rest) = key.strip_suffix(&format!(" {word}")) {
                key = rest.to_owned();
            }
        }
        Self::sort_filter(&key)
    }

    /// The sort name of an item of `kind`: a season by its number, an episode by season and number, as Jellyfin's overrides.
    pub fn sort_key_of(kind: &str, name: &str, season: Option<i32>, number: Option<i32>) -> String {
        match (kind, season, number) {
            ("Season", _, Some(n)) => format!("{n:04}"),
            ("Audio", ..) => format!("{}{}{name}", season.map(|s| format!("{s:04} - ")).unwrap_or_default(), number.map(|n| format!("{n:04} - ")).unwrap_or_default()),
            ("Episode", ..) => format!("{}{}{name}", season.map(|s| format!("{s:03} - ")).unwrap_or_default(), number.map(|n| format!("{n:04} - ")).unwrap_or_default()),
            _ => Self::sort_key(name),
        }
    }

    /// Jellyfin's `NormalizeSortNameFilter`, lowercased: the dashboard's `SortRemoveCharacters` removed and
    /// `SortReplaceCharacters` as spaces (by default `,&-{}'` and `.+%`), digit runs padded to ten, no diacritics.
    // shortcut: non-Latin scripts are not transliterated as Jellyfin's `Transliterated()`, add it if such names sort wrong.
    pub fn sort_filter(text: &str) -> String {
        let rules = crate::jellyfin::sorting::rules();
        let mut cleaned = text.to_lowercase();
        for gone in rules.sort_remove_characters.iter().filter(|c| !c.is_empty()) {
            cleaned = cleaned.replace(gone.as_str(), "");
        }
        for spaced in rules.sort_replace_characters.iter().filter(|c| !c.is_empty()) {
            cleaned = cleaned.replace(spaced.as_str(), " ");
        }
        let mut out = String::with_capacity(cleaned.len() + 9);
        let mut rest = cleaned.as_str();
        while !rest.is_empty() {
            let digits = rest.starts_with(|c: char| c.is_ascii_digit());
            let end = rest.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(rest.len());
            if digits && end < 10 {
                out.extend(std::iter::repeat_n('0', 10 - end));
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
        Self::remove_diacritics(&out)
    }

    /// Latin diacritics removed, case kept: Jellyfin's `RemoveDiacritics()`.
    pub fn remove_diacritics(text: &str) -> String {
        let latin = |c: &char| ('\u{c0}'..='\u{24f}').contains(c) || ('\u{1e00}'..='\u{1eff}').contains(c);
        text.chars().map(|c| if latin(&c) { c.to_string().ascii() } else { c.to_string() }).collect()
    }


    /// Jellyfin's `MetadataField` names in its enum order: a name's index is the field's `MetadataField` value.
    pub const LOCKABLE: [&'static str; 9] = ["Cast", "Genres", "ProductionLocations", "Studios", "Tags", "Name", "Overview", "Runtime", "OfficialRating"];

    /// Whether a provider must leave `field` (a Jellyfin `MetadataField` name) alone.
    pub fn locked(&self, field: &str) -> bool {
        self.lock_data || self.locked_fields.as_ref().is_some_and(|fields| fields.iter().any(|f| f == field))
    }

    /// `tags` as `search_key` cleans them.
    pub fn clean_tags_of(tags: &[String]) -> db::Json<Vec<String>> {
        db::Json(tags.iter().map(|t| Item::search_key(t)).collect())
    }

    /// Replaces the item's `item_values` rows with its tags and studios, one row per value, which Similar counts.
    pub async fn sync_values(&self) -> laravel::Result<()> {
        db::table("item_values").filter(db::col("item_id").eq(self.id)).delete().await?;
        let rows: Vec<_> = [("tag", &self.tags), ("studio", &self.studios)]
            .into_iter()
            .flat_map(|(kind, list)| list.iter().flat_map(move |list| list.iter().map(move |value| values! { item_id: self.id, kind: kind, value: value.clone() })))
            .collect();
        if !rows.is_empty() {
            db::table("item_values").insert(rows).await?;
        }
        Ok(())
    }

    /// Jellyfin's `VideoType`.
    pub fn video_type_name(&self) -> &'static str {
        match self.disc() {
            Some(larafin_disc::Kind::Dvd) => "Dvd",
            Some(larafin_disc::Kind::BluRay) => "BluRay",
            None => "VideoFile",
        }
    }

    /// The DVD or Blu-ray structure the item is, when it is one.
    pub fn disc(&self) -> Option<larafin_disc::Kind> {
        self.path.as_deref().and_then(larafin_disc::kind)
    }

    /// The file on this server, for tools such as ffmpeg that need a path.
    pub fn local_path(&self) -> laravel::Result<PathBuf> {
        media_file(self.path.as_deref().or_abort(404)?)
    }

    /// Whether the item can have media sources (Jellyfin's `IHasMediaSources`); folders such as a series or a season cannot.
    pub fn has_media_sources(&self) -> bool {
        matches!(self.kind.as_str(), "Movie" | "Episode" | "Audio" | "AudioBook" | "Video" | "MusicVideo" | "Trailer")
    }

    /// The codec of the first `kind` stream ("Video", "Audio"), or "" when there is none.
    pub fn codec(&self, kind: &str) -> &str {
        self.media_data().into_iter().flat_map(|m| &m.streams).find(|s| s.kind == kind).and_then(|s| s.codec.as_deref()).unwrap_or("")
    }

    /// Whether a browser plays the file as stored: MP4 or WebM with codecs every browser decodes.
    pub fn browser_playable(&self) -> bool {
        let codec = |kind| self.codec(kind);
        if self.kind == "Audio" {
            return matches!(self.media_data().and_then(|m| m.container.as_deref()), Some("mp3" | "flac" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "webm"));
        }
        match self.media_data().and_then(|m| m.container.as_deref()) {
            Some("mp4" | "m4v") => codec("Video") == "h264" && matches!(codec("Audio"), "aac" | "mp3" | ""),
            Some("webm") => matches!(codec("Video"), "vp8" | "vp9" | "av1") && matches!(codec("Audio"), "opus" | "vorbis" | ""),
            _ => false,
        }
    }

    /// The file as stored, with byte ranges for seeking.
    pub fn stream(&self) -> laravel::Result<Response> {
        let path = self.path.as_deref().or_abort(404)?;
        Ok(storage::disk("media")?.response(path)?.content_type(self.file_content_type()).into_response())
    }

    /// The `Content-Type` of the file as stored: by its container, else by its extension.
    pub fn file_content_type(&self) -> &'static str {
        let extension = self.path.as_deref().and_then(|p| Path::new(p).extension()).and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        match self.media_data().and_then(|m| m.container.as_deref()) {
            Some("mkv") => "video/x-matroska",
            Some("mp4" | "m4v") => "video/mp4",
            Some("webm") => "video/webm",
            Some("avi") => "video/x-msvideo",
            _ => match extension.as_str() {
                "jpg" | "jpeg" => "image/jpeg",
                "png" => "image/png",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "avif" => "image/avif",
                "bmp" => "image/bmp",
                "epub" => "application/epub+zip",
                "pdf" => "application/pdf",
                _ => "application/octet-stream",
            },
        }
    }
}

/// The file behind an item path on the `media` disk; a path with `..` is a 404.
///
/// A disc's index file gives the list of the disc's main title, which opens as one file with `larafin_disc::opening`.
pub fn media_file(path: &str) -> laravel::Result<PathBuf> {
    let file = disk_file("media", path)?;
    if larafin_disc::kind(path).is_none() {
        return Ok(file);
    }
    Ok(larafin_disc::view(&file, &disk_file("local", "discs")?).unwrap_or(file))
}

/// The absolute path of a file on a local disk, for programs like ffmpeg that need one.
pub fn disk_file(disk: &str, path: &str) -> laravel::Result<PathBuf> {
    let path = Some(path).filter(|p| !Path::new(p).components().any(|c| c == Component::ParentDir)).or_abort(404)?;
    let config = laravel::config();
    let Some(DiskConfig::Local(disk)) = config.section::<Filesystems>().disks.get(disk) else {
        return Err(laravel::abort(500));
    };
    Ok(config.section::<App>().base_path.join(&disk.root).join(path.trim_start_matches('/')))
}

#[cfg(test)]
mod tests {
    use super::{Item, Link, inherit_all};
    use std::collections::HashMap;
    use laravel::str::Uuid;

    #[test]
    fn sort_keys_follow_jellyfin() {
        assert_eq!(Item::sort_key("The Matrix"), "matrix");
        assert_eq!(Item::sort_key("Pirates of the Caribbean: At World's End"), "pirates of caribbean: at worlds end");
        assert_eq!(Item::sort_key("Alien 3"), "alien 0000000003");
        assert_eq!(Item::sort_key("Amélie"), "amelie");
        assert_eq!(Item::search_key(" Spider-Man : Été "), "spider man ete");
        assert_eq!(Item::search_key("Æon  Flux/Œuvre ½"), Item::remove_diacritics("Æon  Flux/Œuvre ½").to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
        assert_eq!(Item::sort_key("Mr. & Mrs. Smith"), "mr   mrs  smith");
        assert_eq!(Item::sort_key_of("Season", "Saison 2", None, Some(2)), "0002");
        assert_eq!(Item::sort_key_of("Episode", "Pilot", Some(1), Some(3)), "001 - 0003 - Pilot");
        assert_eq!(Item::sort_key_of("Audio", "Piste Un", None, Some(1)), "0001 - Piste Un");
        assert_eq!(Item::sort_filter("Alien 3"), "alien 0000000003");
    }

    #[test]
    fn children_inherit_the_tags_of_their_series_and_parent() {
        let id = |n: u128| Uuid::from_u128(n);
        let link = |parent, series, tags: &[&str]| Link { parent, series, rating: None, tags: tags.iter().map(|t| t.to_string()).collect() };
        let links = HashMap::from([
            (id(1), link(None, None, &["adult"])),
            (id(2), link(Some(id(1)), Some(id(1)), &[])),
            (id(3), link(Some(id(2)), Some(id(1)), &["sub"])),
        ]);
        let values = inherit_all(&links, "FR");
        assert_eq!(values[&id(3)].tags, ["adult", "sub"]);
        assert_eq!(values[&id(2)].tags, ["adult"]);
        assert_eq!(values[&id(1)].tags, ["adult"]);
    }
}
