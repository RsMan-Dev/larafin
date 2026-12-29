use crate::jellyfin::api::users::UserChoice;
use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasherDefault;

use laravel::db::{self, Condition, IntoExpr, col};
use laravel::stream::{StreamExt, TryStreamExt};
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use larafin_settings::server_id;
use larafin_settings::Tmdb;
use crate::jellyfin::api::browse::{PersonResource, PersonView, favorite_names};
use crate::jellyfin::item_attributes::ItemResource;
use crate::jellyfin::api::search::engine_driver;
use crate::jellyfin::defaults;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::base_item::{BaseItem, extends};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::{self, csv_ids, parse_id};
use crate::models::{Channel, Genre, Image, Item, Library, Person, PlaylistEntry, PlaylistUser, Program, Text, Trailer, TunerHost, User, UserItem};
use crate::policies::AdminPolicy;
pub mod latest;
pub(crate) use crate::jellyfin::api::access::{find_visible, library_allowed, may_see, restricted, user_item, visible, visible_engine, with_languages};

/// A folder as Jellyfin writes it in full: a library, the user's root or playlists folder, a library's physical folder.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(transform = crate::jellyfin::base_item::Kinds("View"))]
pub struct View {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<BaseItem<'static>>")]
    pub(crate) base: BaseItem<'static>,
    #[serde(skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection_type: Option<String>,
    is_folder: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent_id: Option<Option<String>>, // Some(None): the root, whose empty parent Guid Jellyfin writes as null
    #[serde(skip_serializing_if = "Option::is_none")]
    date_created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date_last_media_added: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sort_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_preferences_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chapters: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_delete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_download: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enable_media_source_display: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_access: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_trailer_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    special_feature_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lock_data: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    locked_fields: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    external_urls: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    genres: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    genre_items: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    people: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_trailers: Option<Vec<Trailer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    studios: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taglines: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_ids: Option<HashMap<&'static str, String>>,
}

impl View {
    /// `/Library/MediaFolders` has no user: no user data, play access nor child count.
    fn without_user(self) -> Self {
        let base = BaseItem { user_data: None, child_count: None, ..self.base };
        Self { base, play_access: None, date_last_media_added: None, ..self }
    }

    /// What `Fields` asks for, as Jellyfin gates a folder's properties; the others are left out.
    fn shaped(self, shape: &Shape) -> Self {
        let has = |field: &str| shape.has(field);
        let mut view = self;
        view.etag = view.etag.filter(|_| has("Etag"));
        view.date_created = view.date_created.filter(|_| has("DateCreated"));
        view.date_last_media_added = view.date_last_media_added.filter(|_| has("DateLastMediaAdded"));
        view.chapters = view.chapters.filter(|_| has("Chapters"));
        view.sort_name = view.sort_name.filter(|_| has("SortName"));
        view.display_preferences_id = view.display_preferences_id.filter(|_| has("DisplayPreferencesId"));
        view.base.child_count = view.base.child_count.filter(|_| has("ChildCount"));
        view.can_delete = view.can_delete.filter(|_| has("CanDelete"));
        view.can_download = view.can_download.filter(|_| has("CanDownload"));
        view.enable_media_source_display = view.enable_media_source_display.filter(|_| has("EnableMediaSourceDisplay"));
        view.play_access = view.play_access.filter(|_| has("PlayAccess"));
        view.parent_id = view.parent_id.filter(|_| has("ParentId"));
        view.local_trailer_count = view.local_trailer_count.filter(|_| has("LocalTrailerCount"));
        view.special_feature_count = view.special_feature_count.filter(|_| has("SpecialFeatureCount"));
        (view.lock_data, view.locked_fields) = (view.lock_data.filter(|_| has("Settings")), view.locked_fields.filter(|_| has("Settings")));
        view.external_urls = view.external_urls.filter(|_| has("ExternalUrls"));
        (view.genres, view.genre_items) = (view.genres.filter(|_| has("Genres")), view.genre_items.filter(|_| has("Genres")));
        view.people = view.people.filter(|_| has("People"));
        view.remote_trailers = view.remote_trailers.filter(|_| has("RemoteTrailers"));
        view.studios = view.studios.filter(|_| has("Studios"));
        view.taglines = view.taglines.filter(|_| has("Taglines"));
        view.tags = view.tags.filter(|_| has("Tags"));
        view.provider_ids = view.provider_ids.filter(|_| has("ProviderIds"));
        view
    }
}

/// The media part of an item's detail: every version.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    media_source_count: Option<usize>,
    media_sources: Vec<larafin_media_source::MediaSourceJson>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ItemDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<ItemResource>")]
    item: ItemResource,
    #[serde(flatten)]
    media: Option<MediaDetail>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PersonDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<PersonResource>")]
    person: PersonResource,
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
}

/// What `GET /items/{id}` answers: a library, a person or an item.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Detail {
    Library(View),
    Person(PersonDetail),
    Item(Box<ItemDetail>),
    Year(crate::jellyfin::api::browse::Named),
}

/// What `GET /items` answers: the user's root folders when nothing is asked under a parent, else a page of items.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Listing {
    Roots(Page<View>),
    Items(Page<ItemResource>),
    Found(Page<super::search::Found>),
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Clone)]
pub struct ItemQuery {
    pub(crate) parent_id: Option<String>,
    pub(crate) include_item_types: Option<String>,
    pub(crate) search_term: Option<String>,
    pub(crate) genres: Option<String>,
    pub(crate) tags: Option<String>,
    pub(crate) ids: Option<String>,
    pub(crate) studios: Option<String>,
    pub(crate) studio_ids: Option<String>,
    pub(crate) is_favorite: Option<bool>,
    pub(crate) is_played: Option<bool>,
    pub(crate) is_locked: Option<bool>,
    pub(crate) filters: Option<String>,
    #[serde(default)]
    pub(crate) recursive: Option<bool>,
    pub(crate) sort_by: Option<String>,
    pub(crate) sort_order: Option<String>,
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
    pub(crate) exclude_active_sessions: Option<bool>,
    pub(crate) media_types: Option<String>,
    pub(crate) exclude_item_types: Option<String>,
    #[serde(default = "defaults::yes")]
    pub(crate) group_items: bool,
    pub(crate) person_ids: Option<String>,
    pub(crate) artist_ids: Option<String>,
    pub(crate) album_artist_ids: Option<String>,
    pub(crate) contributing_artist_ids: Option<String>,
    pub(crate) album_ids: Option<String>,
    pub(crate) artists: Option<String>,
    pub(crate) audio_languages: Option<String>,
    pub(crate) subtitle_languages: Option<String>,
    pub(crate) name_starts_with: Option<String>,
    pub(crate) name_starts_with_or_greater: Option<String>,
    pub(crate) name_less_than: Option<String>,
    pub(crate) years: Option<String>,
    pub(crate) exclude_item_ids: Option<String>,
    pub(crate) ancestor_ids: Option<String>,
    pub(crate) parent_index_number: Option<i32>,
    pub(crate) index_number: Option<i32>,
    pub(crate) is_movie: Option<bool>,
    pub(crate) is_series: Option<bool>,
    pub(crate) is_missing: Option<bool>,
    pub(crate) location_types: Option<String>,
    pub(crate) is_hd: Option<bool>,
    #[serde(rename = "is4K")]
    pub(crate) is_4k: Option<bool>,
    pub(crate) min_width: Option<i32>,
    pub(crate) min_height: Option<i32>,
    pub(crate) max_width: Option<i32>,
    pub(crate) max_height: Option<i32>,
}

/// As the request without parameters: `GroupItems` defaults to true, as its serde default.
impl Default for ItemQuery {
    fn default() -> Self {
        Self { parent_id: None, include_item_types: None, search_term: None, genres: None, tags: None, ids: None, studios: None, studio_ids: None, is_favorite: None, is_played: None, is_locked: None, filters: None, recursive: None,
            sort_by: None, sort_order: None, start_index: 0, limit: None, exclude_active_sessions: None, media_types: None, exclude_item_types: None, group_items: true, person_ids: None, artist_ids: None, album_artist_ids: None,
            contributing_artist_ids: None, album_ids: None, artists: None, audio_languages: None, subtitle_languages: None, name_starts_with: None, name_starts_with_or_greater: None, name_less_than: None,
            years: None, exclude_item_ids: None, ancestor_ids: None, parent_index_number: None, index_number: None, is_movie: None, is_series: None, is_missing: None, location_types: None,
            is_hd: None, is_4k: None, min_width: None, min_height: None, max_width: None, max_height: None }
    }
}

impl ItemQuery {
    /// A query narrowed to item types and media types only.
    pub(crate) fn of_kinds(include_item_types: Option<String>, media_types: Option<String>) -> Self {
        Self { include_item_types, media_types, ..Self::default() }
    }

    /// Whether the query narrows the result, as `InternalItemsQuery.HasFilters`; only the criteria this server reads.
    pub(crate) fn has_filters(&self) -> bool {
        let some = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
        [&self.search_term, &self.include_item_types, &self.exclude_item_types, &self.genres, &self.tags, &self.studios, &self.studio_ids, &self.person_ids, &self.artist_ids,
            &self.album_artist_ids, &self.contributing_artist_ids, &self.album_ids, &self.artists, &self.audio_languages, &self.subtitle_languages, &self.years,
            &self.exclude_item_ids, &self.media_types, &self.filters]
            .into_iter()
            .any(some)
            || self.is_favorite.is_some() || self.is_played.is_some() || self.is_locked.is_some() || self.is_movie.is_some() || self.is_series.is_some()
            || self.ancestor_ids.is_some() || self.parent_index_number.is_some() || self.index_number.is_some()
            || self.is_missing.is_some() || self.location_types.is_some() || self.is_hd.is_some() || self.is_4k.is_some()
            || self.min_width.is_some() || self.min_height.is_some() || self.max_width.is_some() || self.max_height.is_some()
    }

    /// The favorite flag the query asks for, if any, and the query without it: a favorite is kept on a person, genre or
    /// studio, not on the items they carry, so `conditions` must not see it.
    pub(crate) fn take_favorite(&self) -> (Option<bool>, Self) {
        let favorite = self.is_favorite.or(larafin_media_source::csv(self.filters.as_deref().unwrap_or_default()).iter().any(|f| f == "IsFavorite").then_some(true));
        let filters = self.filters.as_deref().map(|f| larafin_media_source::csv(f).into_iter().filter(|t| t != "IsFavorite").collect::<Vec<_>>().join(","));
        (favorite, Self { is_favorite: None, filters, ..self.clone() })
    }
}

/// A library as Jellyfin's `CollectionFolder`, under the user's root.
pub(crate) fn view(library: &Library, children: i64, server_id: &str, rules: &crate::models::SortRules) -> View {
    let folder = folder(library.id.simple().to_string(), &library.name, "CollectionFolder", Some(library.kind.as_str()).filter(|k| !k.is_empty()), library.created_at.to_string(), children, server_id, rules);
    View { parent_id: Some(Some(super::extras::root_id())), etag: Some(crate::jellyfin::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// The physical folder of a library path, as Jellyfin's `Folder` an item's `ParentId` names.
fn physical_folder(library: &Library, path: &str, children: i64, server_id: &str, rules: &crate::models::SortRules) -> View {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    let folder = folder(crate::jellyfin::name_id::folder_id(path).simple().to_string(), name, "Folder", None, library.created_at.to_string(), children, server_id, rules);
    View { etag: Some(crate::jellyfin::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// A folder of the user's root: a library, the playlists folder, or the root itself.
#[allow(clippy::too_many_arguments)]
pub(crate) fn folder(id: String, name: &str, kind: &'static str, collection_type: Option<&str>, created_at: String, children: i64, server_id: &str, rules: &crate::models::SortRules) -> View {
    let user_data = resources::UserDataResource::untouched(id.clone(), parse_id(&id).unwrap_or_default());
    let base = BaseItem { location_type: Some("FileSystem"), user_data: Some(user_data), child_count: Some(children.max(0) as u64),
        ..BaseItem::new(kind, id.clone(), name.to_owned(), server_id.to_owned(), "Unknown") };
    View {
        base,
        date_created: Some(created_at),
        date_last_media_added: Some(resources::NEVER),
        sort_name: Some(rules.key(name)),
        display_preferences_id: Some(id.clone()),
        chapters: Some([]),
        can_delete: Some(false),
        can_download: Some(false),
        enable_media_source_display: Some(true),
        play_access: Some("Full"),
        local_trailer_count: Some(0),
        special_feature_count: Some(0),
        etag: Some(crate::jellyfin::name_id::etag(&id)),
        collection_type: collection_type.map(str::to_owned),
        is_folder: true,
        parent_id: None,
        lock_data: Some(false),
        locked_fields: Some([]),
        external_urls: Some([]),
        genres: Some([]),
        genre_items: Some([]),
        people: Some([]),
        remote_trailers: Some(Vec::new()),
        studios: Some([]),
        taglines: Some([]),
        tags: Some([]),
        provider_ids: Some(HashMap::new()),
    }
}

/// `GET /Library/MediaFolders`: one entry per library.
pub async fn views(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Page<View>>> {
    // As Jellyfin's RequiresElevation: the libraries' paths and ids are the administrators' to see.
    me.authorize(AdminPolicy::manage, ()).await?;
    let items: Vec<View> = library_views(server_id(), None).await?.into_iter().map(View::without_user).collect();
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// `GET /UserViews`: one entry per library the user may open, the grouped libraries merged by kind.
pub async fn user_views(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<View>>> {
    let rules = crate::models::current_sort_rules().await?;
    let user = choice.user(me).await?;
    // Independent reads, pipelined on the connection: one round trip for all of them.
    let (mut items, groups, kinds, live) = tokio::try_join!(
        library_views(server_id(), Some(user.clone())),
        grouped(user.clone()),
        kind_counts(user.clone()),
        live_tv_view(user.clone(), server_id()),
    )?;
    let boxsets = kinds.get("BoxSet").is_some_and(|n| *n > 0);
    let playlists = kinds.get("Playlist").copied().unwrap_or(0);
    let libraries = items.len() as i64;
    let mut merged = Vec::new();
    for (kind, id, members) in groups {
        let members: Vec<String> = members.iter().map(|l| l.simple().to_string()).collect();
        let children = items.iter().filter(|v| members.contains(&v.base.id.to_string())).filter_map(|v| v.base.child_count).sum::<u64>();
        items.retain(|v| !members.contains(&v.base.id.to_string()));
        merged.push(folder(id.simple().to_string(), group_name(&kind), "UserView", Some(kind.as_str()), user.created_at.to_string(), children as i64, server_id(), &rules));
    }
    // As Jellyfin 12, the collections and playlists views show once the user can see one of their items.
    items.retain(|v| boxsets || v.collection_type.as_deref() != Some("boxsets"));
    let playlists = (playlists > 0).then(|| folder(playlists_view_id(&user).simple().to_string(), "Playlists", "UserView", Some("playlists"), user.created_at.to_string(), playlists, server_id(), &rules));
    let folders = crate::jellyfin::access::saved("system")["EnableFolderView"].as_bool().unwrap_or(false)
        .then(|| folder(folders_view_id().simple().to_string(), "Folders", "UserView", Some("folders"), user.created_at.to_string(), libraries, server_id(), &rules));
    let extra = merged.into_iter().map(Some).chain([live, playlists, folders]).flatten();
    for view in extra {
        items.insert(items.partition_point(|v| v.sort_name < view.sort_name), view);
    }
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// Jellyfin's internal Live TV folder: a view for the users with Live TV access, once a tuner exists.
async fn live_tv_view(user: User, server_id: &str) -> laravel::Result<Option<View>> {
    let rules = crate::models::current_sort_rules().await?;
    let first = TunerHost::query().order_by(TunerHost::created_at).first().await?;
    let Some(tuner) = first.filter(|_| resources::policy(&user).enable_live_tv_access) else { return Ok(None) };
    let id = crate::jellyfin::name_id::name_id("UserView", "livetv").simple().to_string();
    let name = crate::jellyfin::strings::server("HeaderLiveTV", &[]).await?;
    Ok(Some(folder(id, &name, "UserView", Some("livetv"), crate::jellyfin::item_attributes::ticks_text(&tuner.created_at), 0, server_id, &rules)))
}

/// The visible BoxSets and Playlists of the user, counted by kind in one query.
async fn kind_counts(user: User) -> laravel::Result<HashMap<String, i64>> {
    let rows: Vec<KindCount> = db::table("items").select(("kind", col("*").count().alias("total"))).filter(Item::kind.is_in(["BoxSet", "Playlist"]) & visible(&user).await?).group_by(["kind"]).get().await?;
    Ok(rows.into_iter().map(|r| (r.kind, r.total)).collect())
}

async fn libraries_by_name() -> laravel::Result<Vec<Library>> {
    Library::query().order_by(Library::name).get().await
}

const LIBRARY_CHILDREN_KEY: &str = "jellyfin.library_children";

/// The number of top-level children per library: the model query has no group_by or aggregate select. Cached a minute;
/// a scan or a library change forgets it.
async fn library_children() -> laravel::Result<HashMap<Uuid, i64>> {
    laravel::cache::store("memory")?.remember(LIBRARY_CHILDREN_KEY, 1.minutes(), || async {
        Ok(db::table("items")
            .select(("library_id", col("*").count().alias("children")))
            .filter(col("parent_id").is_null() & col("owner_id").is_null() & !col("library_id").is_null())
            .group_by(["library_id"])
            .get::<LibraryCount>()
            .await?
            .into_iter()
            .map(|c| (c.library_id, c.children))
            .collect::<HashMap<_, _>>())
    }).await
}

/// Forgets the child counts of the libraries, after a scan or a library created or removed.
pub(crate) async fn forget_library_children() -> laravel::Result<()> {
    laravel::cache::store("memory")?.forget(LIBRARY_CHILDREN_KEY).await?;
    Ok(())
}

/// One `CollectionFolder` per library, by name.
async fn library_views(server_id: &str, user: Option<User>) -> laravel::Result<Vec<View>> {
    let rules = crate::models::current_sort_rules().await?;
    let (mut libraries, counts) = tokio::try_join!(libraries_by_name(), library_children())?;
    libraries.retain(|l| user.as_ref().is_none_or(|u| library_allowed(u, Some(l.id))));
    // One cover read per library, pipelined together rather than one after another.
    let ids: Vec<Uuid> = libraries.iter().map(|l| l.id).collect();
    let covers = laravel::stream::iter(ids.clone().into_iter().map(super::images::cover)).buffered(ids.len().max(1)).try_collect::<Vec<_>>().await?;
    Ok(libraries.iter().zip(covers).map(|(library, cover)| {
        let mut folder = view(library, counts.get(&library.id).copied().unwrap_or(0), server_id, &rules);
        if let Some(cover) = cover {
            folder.base.image_tags = Some([(Text::borrowed("Primary"), Image::cache_tag(&cover))].into_iter().collect());
        }
        folder
    }).collect())
}

/// The user's GroupedFolders by kind (`movies` or `tvshows`): the merged view's id and the libraries, when there are two or more.
async fn grouped(user: User) -> laravel::Result<Vec<(String, Uuid, Vec<Uuid>)>> {
    let ids: Vec<Uuid> = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default().grouped_folders.iter().filter_map(|id| parse_id(id)).collect();
    let mut groups: Vec<(String, Uuid, Vec<Uuid>)> = Vec::new();
    if ids.is_empty() {
        return Ok(groups);
    }
    for library in Library::query().filter(Library::id.is_in(ids)).order_by(Library::name).get().await? {
        if !matches!(library.kind.as_str(), "movies" | "tvshows") {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == library.kind) {
            Some(group) => group.2.push(library.id),
            None => groups.push((library.kind.clone(), grouped_view_id(&user, &library.kind), vec![library.id])),
        }
    }
    groups.retain(|g| g.2.len() > 1);
    Ok(groups)
}

/// The id of a user's merged view of one kind, as Jellyfin's named views: from the user's id and the kind.
fn grouped_view_id(user: &User, kind: &str) -> Uuid {
    crate::jellyfin::name_id::guid(&format!("MediaBrowser.Controller.Entities.UserView38_namedview_{}{kind}", user.id.simple()))
}

fn group_name(kind: &str) -> &'static str {
    if kind == "movies" { "Movies" } else { "TV Shows" }
}

/// The Folders view's id, a name id of a fixed name as Live TV's.
fn folders_view_id() -> Uuid {
    crate::jellyfin::name_id::name_id("UserView", "folders")
}

/// Jellyfin's id for its playlists folder under the default data path: `GetNewItemId("data\\playlists", PlaylistsFolder)`.
fn playlists_id() -> Uuid {
    crate::jellyfin::name_id::guid("Emby.Server.Implementations.Playlists.PlaylistsFolderdata\\playlists")
}

/// The user's own view of the playlists folder, as Jellyfin's `GetNamedViewId`.
fn playlists_view_id(user: &User) -> Uuid {
    crate::jellyfin::name_id::guid(&format!("MediaBrowser.Controller.Entities.UserView38_namedview_{}{}playlists", user.id.simple(), playlists_id().simple()))
}

/// The user's playlists folder, the last root entry of a user's listing, as Jellyfin's `ManualPlaylistsFolder`.
async fn playlists_folder(user: &User, server_id: &str) -> laravel::Result<View> {
    let rules = crate::models::current_sort_rules().await?;
    let children = Item::query().filter(Item::kind.eq("Playlist") & visible(user).await?).count().await?;
    let id = playlists_id().simple().to_string();
    Ok(View { parent_id: Some(Some(super::extras::root_id())), ..folder(id, "Playlists", "ManualPlaylistsFolder", Some("playlists"), user.created_at.to_string(), children as i64, server_id, &rules) })
}

/// The library `id` names, by its own id or by the id of one of its physical folders (then with that path).
pub(crate) async fn library_of(id: Uuid) -> laravel::Result<Option<(Library, Option<String>)>> {
    Ok(Library::query().get().await?.into_iter().find_map(|l| {
        let path = l.paths.iter().find(|p| crate::jellyfin::name_id::folder_id(p) == id).cloned();
        (l.id == id || path.is_some()).then_some((l, path))
    }))
}

/// The search term, unless blank.
pub(crate) fn searched(query: &ItemQuery) -> Option<&str> {
    query.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Exact names first, then prefixes, then word prefixes, then the rest: the tiers of Jellyfin's search score.
pub(crate) fn by_score(items: db::Builder<Item>, term: &str) -> db::Builder<Item> {
    let key = Item::search_key(term);
    items
        .order_by(db::expr(Item::search_name.eq(key.as_str())).desc())
        .order_by(db::expr(Item::search_name.starts_with(&key)).desc())
        // A prefix outranks a word prefix whether or not it is one too.
        .order_by(db::expr(Item::search_name.starts_with(&key) | Item::search_name.contains(format!("{key} "))).desc())
}

/// What a `ParentId` names, read once: its id, its kind when it is a BoxSet or a Playlist, and the library it is or lies in.
pub(crate) struct Parent {
    id: Uuid,
    special: Vec<String>,
    library: Option<(Library, Option<String>)>,
}

pub(crate) async fn parent_of(id: Uuid) -> laravel::Result<Parent> {
    let (kinds, library) = tokio::try_join!(Item::query().filter(Item::id.eq(id)).pluck(Item::kind), library_of(id))?;
    Ok(Parent { id, special: kinds.into_iter().filter(|k| k == "BoxSet" || k == "Playlist").collect(), library })
}

/// Whether the user may open the folder at `id`: its library, or the item itself. An unknown id is the user's root, open to all.
async fn parent_visible(user: &User, id: Uuid) -> laravel::Result<bool> {
    match library_of(id).await? {
        Some((library, _)) => Ok(library_allowed(user, Some(library.id))),
        None => Ok(match Item::find(id).await? {
            Some(item) => may_see(user, &item).await?,
            None => true,
        }),
    }
}

async fn parent_in(query: &ItemQuery) -> laravel::Result<Option<Parent>> {
    match query.parent_id.as_deref().and_then(parse_id) {
        Some(id) => Ok(Some(parent_of(id).await?)),
        None => Ok(None),
    }
}

/// The user's filters as conditions on items, one per clause.
pub(crate) async fn conditions(user: &User, query: &ItemQuery) -> laravel::Result<Vec<Condition>> {
    conditions_with(user, query, parent_in(query).await?).await
}

/// The conditions the search engine runs for the query's filters without its term, when they cover all of the SQL
/// ones but `visible`, which the engine's callers add for a restricted user; `None` otherwise.
pub(crate) async fn engine_conditions(user: &User, query: &ItemQuery) -> laravel::Result<Option<Vec<Condition>>> {
    let query = ItemQuery { search_term: None, ..query.clone() };
    let (_, engine, complete) = split_conditions(user, &query, parent_in(&query).await?).await?;
    Ok(complete.then_some(engine))
}

/// The SQL conditions and, when the engine can run them all, the engine's (without `visible`, see `engine_conditions`),
/// from one reading of the parent.
pub(crate) async fn conditions_and_engine(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<(Vec<Condition>, Option<Vec<Condition>>)> {
    let (mut conds, engine, complete) = split_conditions(user, query, parent).await?;
    conds.push(visible(user).await?);
    let complete = complete && query.search_term.is_none();
    Ok((conds, complete.then_some(engine)))
}

/// `conditions` with the parent already read by `parent_of`.
pub(crate) async fn conditions_with(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<Vec<Condition>> {
    let mut conds = split_conditions(user, query, parent).await?.0;
    conds.push(visible(user).await?);
    Ok(conds)
}

/// The code of the one letter that a name bound compares as exactly as SQL does: the engine's `initial` is the
/// first character's, and sort names compare by bytes (Postgres's column is "C"); `None` for any other bound.
fn initial_of(bound: &str, rules: &crate::models::SortRules) -> Option<i64> {
    let sort = rules.filter(bound);
    let mut chars = sort.chars();
    let letter = chars.next().filter(|_| chars.next().is_none() && sort == bound.to_lowercase())?;
    Some(i64::from(u32::from(letter)))
}

/// The SQL conditions, the ones the search engine runs too, and whether the engine's are all of the SQL ones but `visible`.
/// Whether the `IncludeItemTypes` and `ExcludeItemTypes` of `query` let items of `kind` through.
fn lists_kind(query: &ItemQuery, kind: &str) -> bool {
    let named = |kinds: Option<&str>| kinds.is_some_and(|kinds| larafin_media_source::csv(kinds).iter().any(|k| k == kind));
    (query.include_item_types.is_none() || named(query.include_item_types.as_deref())) && !named(query.exclude_item_types.as_deref())
}

async fn split_conditions(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<(Vec<Condition>, Vec<Condition>, bool)> {
    let rules = crate::models::current_sort_rules().await?;
    // `visible` is added by the callers, the engine's ones with their own (a second read of the playlists here).
    let mut conds = vec![Item::primary_version_id.is_null()];
    // The conditions the search engine runs itself, so that it returns only the keys that can pass.
    let mut engine = vec![Item::primary_version_id.is_null()];
    // Dedicated engines only: `database` can't filter on `initial`, nor on the document fields it has no column for.
    let dedicated = !matches!(engine_driver().as_str(), "database" | "discard");
    // As Jellyfin, extras have no top parent so only a query by ids reaches them.
    if query.ids.is_none() {
        both(&mut conds, &mut engine, Item::owner_id.is_null());
        if query.parent_id.is_none() && let Some(boxsets) = super::access::listed_boxsets(user) {
            both(&mut conds, &mut engine, boxsets);
        }
    }
    if let Some(Parent { id, special, library }) = parent {
        let recursive = query.recursive == Some(true);
        let (boxset, playlist) = (special.iter().any(|k| k == "BoxSet"), special.iter().any(|k| k == "Playlist"));
        let library = library.map(|(l, _)| l.id);
        // A merged view of GroupedFolders lists the items of its libraries, as its library alone would.
        if let Some((_, _, members)) = grouped(user.clone()).await?.into_iter().find(|g| g.1 == id) {
            both(&mut conds, &mut engine, Item::library_id.is_in(members));
            if !recursive {
                both(&mut conds, &mut engine, Item::parent_id.is_null());
            }
        } else {
            match (library, recursive) {
                // The playlists folder, also by the user's id it carried before.
                _ if id == playlists_id() || id == user.id || id == playlists_view_id(user) => both(&mut conds, &mut engine, Item::kind.eq("Playlist")),
                _ if boxset => {
                    conds.push(Item::id.is_in(db::table("collection_item").select(["item_id"]).filter(col("collection_id").eq(id))));
                    if dedicated { engine.push(col("collections").eq(id)); }
                }
                _ if playlist => {
                    conds.push(Item::id.is_in(PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(id)).select_column(PlaylistEntry::item_id)));
                    if dedicated { engine.push(col("playlists").is_in(vec![id])); }
                }
                // Jellyfin lists under a library the collections holding one of its items.
                // shortcut: a physical folder of a library with several paths lists the whole library, split by path if one asks.
                // A listing whose types leave the BoxSets out skips that lookup, as the films screen.
                (Some(id), true) if !lists_kind(query, "BoxSet") => both(&mut conds, &mut engine, Item::library_id.eq(id)),
                (Some(id), true) => {
                    let sets = db::table("collection_item").filter(col("item_id").is_in(Item::query().filter(Item::library_id.eq(id)).select_column(Item::id)));
                    if dedicated {
                        // The engine has no join: the sets are read first, so the whole listing can still run in it.
                        let sets: Vec<Uuid> = sets.distinct().pluck("collection_id").await?;
                        both(&mut conds, &mut engine, Item::library_id.eq(id) | Item::id.is_in(sets));
                    } else {
                        conds.push(Item::library_id.eq(id) | Item::id.is_in(sets.select(["collection_id"])));
                    }
                }
                (Some(id), false) => both(&mut conds, &mut engine, Item::library_id.eq(id) & Item::parent_id.is_null()),
                (None, true) => both(&mut conds, &mut engine, Item::parent_id.eq(id) | Item::series_id.eq(id)),
                (None, false) => both(&mut conds, &mut engine, Item::parent_id.eq(id)),
            }
        }
    }
    if let Some(kinds) = query.include_item_types.as_deref() {
        both(&mut conds, &mut engine, Item::kind.is_in(larafin_media_source::csv(kinds)));
    }
    if let Some(kinds) = query.exclude_item_types.as_deref() {
        both(&mut conds, &mut engine, Item::kind.is_not_in(larafin_media_source::csv(kinds)));
    }
    if let Some(types) = query.media_types.as_deref().filter(|t| !t.is_empty()) {
        // Only movies and episodes carry a media type here, and it is Video.
        let video = larafin_media_source::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video"));
        both(&mut conds, &mut engine, Item::kind.is_in(if video { vec!["Movie", "Episode", "Video", "MusicVideo"] } else { Vec::new() }));
    }
    if let Some(ids) = query.person_ids.as_deref() {
        let ids = csv_ids(ids);
        conds.push(Item::people.exists_where(Person::id.is_in(ids.clone())));
        if dedicated { engine.push(col("people").is_in(ids)); }
    }
    // Artists are named on the tracks and albums; the ids are those of the MusicArtist items.
    if let Some(ids) = query.artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_artist(&names) | with_album_artist(&names));
        if dedicated { engine.push(engine_any("artists", &names) | engine_any("album_artists", &names)); }
    }
    if let Some(ids) = query.contributing_artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_artist(&names));
        engine.push(engine_any("artists", &names));
    }
    if let Some(ids) = query.album_artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_album_artist(&names));
        if dedicated { engine.push(engine_any("album_artists", &names)); }
    }
    if let Some(names) = query.artists.as_deref() {
        let names = names.split('|').map(String::from).collect::<Vec<_>>();
        conds.push(with_artist(&names));
        engine.push(engine_any("artists", &names));
    }
    if let Some(ids) = query.album_ids.as_deref() {
        both(&mut conds, &mut engine, Item::parent_id.is_in(csv_ids(ids)));
    }
    if let Some(genres) = query.genres.as_deref() {
        let names = genres.split('|').map(String::from).collect::<Vec<_>>();
        conds.push(Item::genres.exists_where(Genre::name.is_in(names.clone())));
        if dedicated { engine.push(engine_any("genres", &names)); }
    }
    // Jellyfin matches the item's own tags by CleanValue, not those it inherits.
    if let Some(tags) = query.tags.as_deref() {
        let keys = tags.split('|').map(Item::search_key).collect::<Vec<_>>();
        conds.push(any_of(keys.iter().map(|t| Item::clean_tags.json_contains(t.as_str()))));
        engine.push(engine_any("clean_tags", &keys));
    }
    let mut studios: Vec<String> = query.studios.as_deref().map(|s| s.split('|').map(String::from).collect()).unwrap_or_default();
    if let Some(ids) = query.studio_ids.as_deref() {
        let wanted = larafin_media_source::csv(ids);
        studios.extend(crate::jellyfin::api::browse::all_studio_names().await?.into_iter().filter(|n| wanted.contains(&resources::studio_id(n))));
    }
    if query.studios.is_some() || query.studio_ids.is_some() {
        conds.push(any_of(studios.iter().map(|n| Item::studios.json_contains(n.as_str()))));
        engine.push(engine_any("studios", &studios));
    }
    if let Some(ids) = query.ids.as_deref() {
        both(&mut conds, &mut engine, Item::id.is_in(csv_ids(ids)));
    }
    if let Some(ids) = query.exclude_item_ids.as_deref() {
        both(&mut conds, &mut engine, Item::id.is_not_in(csv_ids(ids)));
    }
    // SQL only: the search documents index these numbers as sortable alone, so the engine is left out (`complete` is false).
    if let Some(ids) = query.ancestor_ids.as_deref() {
        let ids = csv_ids(ids);
        conds.push(Item::series_id.is_in(ids.clone()) | Item::parent_id.is_in(ids.clone()) | Item::library_id.is_in(ids));
    }
    if let Some(n) = query.parent_index_number {
        conds.push(Item::parent_index_number.eq(n));
    }
    if let Some(n) = query.index_number {
        conds.push(Item::index_number.eq(n));
    }
    let letter =|bound: &str| initial_of(bound, &rules).filter(|_| dedicated);
    if let Some(prefix) = query.name_starts_with.as_deref() {
        conds.push(Item::sort_name.starts_with(rules.filter(prefix)) | Item::sort_name.starts_with(prefix.to_lowercase()));
        if let Some(code) = letter(prefix) {
            engine.push(col("initial").eq(code));
        }
    }
    // Jellyfin compares these bounds, normalized as its SortName, with that SortName.
    if let Some(bound) = query.name_starts_with_or_greater.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.ge(rules.filter(bound)));
        if let Some(code) = letter(bound) {
            engine.push(col("initial").ge(code));
        }
    }
    if let Some(bound) = query.name_less_than.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.lt(rules.filter(bound)));
        if let Some(code) = letter(bound) {
            engine.push(col("initial").lt(code));
        }
    }
    if let Some(list) = query.years.as_deref() {
        both(&mut conds, &mut engine, Item::year.is_in(larafin_media_source::csv(list).iter().filter_map(|y| y.parse().ok()).collect::<Vec<i32>>()));
    }
    // As Jellyfin, these flags describe programmes: other items are neither, unless a movie query asks for movies.
    let types = query.include_item_types.as_deref().unwrap_or("");
    let movie_types = larafin_media_source::csv(types).iter().any(|t| t == "Movie" || t == "Trailer");
    if query.is_series == Some(true) || (query.is_movie == Some(true) && !types.is_empty() && !movie_types) {
        both(&mut conds, &mut engine, Item::id.is_in(Vec::<Uuid>::new()));
    }
    if let Some(list) = query.audio_languages.as_deref() {
        conds.push(with_languages("Audio", list, false));
        engine.push(with_languages("Audio", list, true));
    }
    if let Some(list) = query.subtitle_languages.as_deref() {
        conds.push(with_languages("Subtitle", list, false));
        engine.push(with_languages("Subtitle", list, true));
    }
    if let Some(locked) = query.is_locked {
        both(&mut conds, &mut engine, Item::lock_data.eq(locked));
    }
    // Every item is a file on disk, none virtual nor missing. Jellyfin reads one to three location types as
    // `IsVirtualItem = types.Contains(Virtual)`, so a list naming `Virtual` matches none.
    let locations = query.location_types.as_deref().map(larafin_media_source::csv).unwrap_or_default();
    if query.is_missing == Some(true) || ((1..4).contains(&locations.len()) && locations.iter().any(|l| l == "Virtual")) {
        both(&mut conds, &mut engine, Item::id.is_in(Vec::<Uuid>::new()));
    }
    // The frame is a column only SQL reads: the search engine's documents carry none, so these conditions stay out of `engine`.
    match resolution(query.is_hd == Some(false), query.is_hd == Some(true), query.is_4k == Some(true)) {
        Some(bucket) => {
            let passing = || Item::query().filter(bucket.clone());
            // A folder answers on its descendants: its children, the episodes of its series, and the members of its BoxSet.
            let folder = Item::id.is_in(passing().filter(Item::parent_id.is_not_null()).select_column(Item::parent_id))
                | Item::id.is_in(passing().filter(Item::series_id.is_not_null()).select_column(Item::series_id))
                | Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").is_in(passing().select_column(Item::id))));
            conds.push((Item::kind.is_in(Item::LEAF_KINDS) & bucket.clone()) | (!Item::kind.is_in(Item::LEAF_KINDS) & folder));
        }
        // As Jellyfin, a resolution filter with no bucket asked for (`is4K=false` alone) matches nothing.
        None if query.is_hd.is_some() || query.is_4k.is_some() => conds.push(Item::id.is_in(Vec::<Uuid>::new())),
        None => {}
    }
    if let Some(n) = query.min_width {
        conds.push(Item::width.ge(n) | version_of(Item::width.ge(n)));
    }
    if let Some(n) = query.min_height {
        conds.push(Item::height.ge(n) | version_of(Item::height.ge(n)));
    }
    if let Some(n) = query.max_width {
        conds.push(Item::width.le(n) & !version_of(Item::width.gt(n)));
    }
    if let Some(n) = query.max_height {
        conds.push(Item::height.le(n) & !version_of(Item::height.gt(n)));
    }
    if let Some(term) = searched(query) {
        // shortcut: dedicated engines return at most 1000 keys, raise with .limit() if a term can match more.
        // The database engine's filters would repeat the outer query's and cost SQLite its covering index.
        let filters = if dedicated { engine.as_slice() } else { &[] };
        let mut found = filters.iter().cloned().fold(Item::search(Item::search_key(term)), |search, c| search.filter(c)).keys().await?;
        // As 12.4's provider, the sort name also matches when it holds the term's sort shape ("a martinez" as "martinez");
        // read apart so that an empty match leaves the filtered query nothing to scan.
        let shape = rules.key(term);
        if !shape.is_empty() {
            found.extend(Item::query().filter(Item::sort_name.contains(shape)).pluck(Item::id).await?);
        }
        conds.push(Item::id.is_in(found));
    }
    let mut flags = larafin_media_source::csv(query.filters.as_deref().unwrap_or_default());
    match query.is_favorite {
        Some(true) => flags.push("IsFavorite".to_owned()),
        Some(false) => {
            conds.push(!user_item(user, UserItem::is_favorite.eq(true)));
            if dedicated { engine.push(col("favorite_of").is_not_in(vec![user.id])); }
        }
        None => {}
    }
    if let Some(played) = query.is_played {
        flags.push(if played { "IsPlayed" } else { "IsUnplayed" }.to_owned());
    }
    // As Jellyfin's ApplyFilters, opposite filters together are an ArgumentException: a 400.
    if [("IsFolder", "IsNotFolder"), ("IsPlayed", "IsUnplayed"), ("Likes", "Dislikes")].iter().any(|(a, b)| flags.iter().any(|f| f == a) && flags.iter().any(|f| f == b)) {
        return Err(laravel::abort(400));
    }
    for flag in flags {
        // The likes have no document field the engine reads: they stay in SQL.
        let (sql, document) = match flag.as_str() {
            "IsFolder" => (!Item::kind.is_in(Item::LEAF_KINDS), None),
            "IsNotFolder" => (Item::kind.is_in(Item::LEAF_KINDS), None),
            "Dislikes" => (user_item(user, UserItem::likes.eq(false)), None),
            "IsFavorite" => (user_item(user, UserItem::is_favorite.eq(true)), Some(col("favorite_of").is_in(vec![user.id]))),
            "IsPlayed" => (user_item(user, UserItem::played.eq(true)), Some(col("played_by").is_in(vec![user.id]))),
            "IsUnplayed" => (!user_item(user, UserItem::played.eq(true)), Some(col("played_by").is_not_in(vec![user.id]))),
            "IsResumable" => (user_item(user, UserItem::position_ms.gt(0)), Some(col("resumable_for").is_in(vec![user.id]))),
            "Likes" => (user_item(user, UserItem::likes.eq(true)), None),
            "IsFavoriteOrLikes" => (user_item(user, UserItem::is_favorite.eq(true) | UserItem::likes.eq(true)), None),
            _ => continue,
        };
        conds.push(sql);
        if let Some(document) = document.filter(|_| dedicated) { engine.push(document); }
    }
    let complete = conds.len() == engine.len();
    Ok((conds, engine, complete))
}

/// A condition that both SQL and the search engine run.
fn both(conds: &mut Vec<Condition>, engine: &mut Vec<Condition>, condition: Condition) {
    engine.push(condition.clone());
    conds.push(condition);
}

const HD_WIDTH: i32 = 1200;
const UHD_WIDTH: i32 = 3800;
const UHD_HEIGHT: i32 = 2100;

/// The items whose version (an item with this one as `primary_version_id`) meets `dimension`, as their primary.
fn version_of(dimension: Condition) -> Condition {
    Item::id.is_in(Item::query().filter(Item::primary_version_id.is_not_null() & dimension).select_column(Item::primary_version_id))
}

/// Jellyfin's resolution buckets (`TranslateQuery`) for the asked ones, OR'd: SD under 1200 wide; HD from 1200 wide, not 4K;
/// 4K from 3800 wide or 2100 tall. A version placed in a bucket places its primary, and an unknown frame is never 4K.
fn resolution(sd: bool, hd: bool, uhd: bool) -> Option<Condition> {
    let (w, h) = (Item::width, Item::height);
    let (version_sd, version_hd, version_4k) = (version_of(w.gt(0) & w.lt(HD_WIDTH)), version_of(w.ge(HD_WIDTH)), version_of(w.ge(UHD_WIDTH) | h.ge(UHD_HEIGHT)));
    let not_4k = (w.lt(UHD_WIDTH) | w.is_null()) & (h.lt(UHD_HEIGHT) | h.is_null());
    let mut buckets = Vec::new();
    if sd {
        buckets.push(((w.gt(0) & w.lt(HD_WIDTH)) | version_sd) & !version_hd.clone() & !version_4k.clone());
    }
    if hd {
        buckets.push((w.ge(HD_WIDTH) | version_hd) & not_4k & !version_4k.clone());
    }
    if uhd {
        buckets.push(w.ge(UHD_WIDTH) | h.ge(UHD_HEIGHT) | version_4k);
    }
    buckets.into_iter().reduce(|a, b| a | b)
}

/// The names of the music artists with these ids.
async fn artist_names(ids: &str) -> laravel::Result<Vec<String>> {
    let ids: Vec<Uuid> = csv_ids(ids);
    Item::query().filter(Item::kind.eq("MusicArtist") & Item::id.is_in(ids)).pluck(Item::name).await
}

/// The conditions ORed, or none when there are none: an empty list matches no item.
fn any_of(conditions: impl Iterator<Item = Condition>) -> Condition {
    conditions.reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()))
}

/// The engine's form of `any_of` over an array field: an element of `field` equals one of `values`.
fn engine_any(field: &str, values: &[String]) -> Condition {
    col(field).is_in(values.to_vec())
}

/// Items whose artists include one of these names; none when the list is empty.
fn with_artist(names: &[String]) -> Condition {
    any_of(names.iter().map(|n| Item::artists.json_contains(n.as_str())))
}

/// The albums of these artists, and their tracks; an album not migrated yet has its `artists` as album artists.
fn with_album_artist(names: &[String]) -> Condition {
    let own = names.iter().map(|n| Item::album_artist_list.json_contains(n.as_str()) | (Item::album_artist_list.is_null() & Item::artists.json_contains(n.as_str()))).reduce(|a, b| a | b);
    let own = own.unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()));
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & own).select_column(Item::id);
    Item::id.is_in(albums.clone()) | Item::parent_id.is_in(albums)
}

/// TrailersController: the items listing restricted to trailers, for the user asked.
pub async fn trailers(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, shape: Query<Shape>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    query.include_item_types = Some("Trailer".into());
    index(Authenticated(me), Query(choice), Query(query), shape).await
}

/// `GET /items`: a filtered, sorted page of items.
pub async fn index(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    let user = choice.user(me).await?;
    if query.include_item_types.as_deref() == Some("TvChannel") {
        return Ok(super::live_tv::channel_page(&user, query.start_index, query.limit, &Default::default(), true, server_id()).await?.into_response().into());
    }
    if let Some(id) = query.parent_id.as_deref().and_then(parse_id) {
        // As Jellyfin's IsVisible on the parent: a folder the user may not open answers 401, not an empty page.
        if !parent_visible(&user, id).await? {
            return Err(laravel::abort(401));
        }
        // As Jellyfin, a library lists its items recursively when a type is asked and Recursive is not given.
        if query.recursive.is_none() && query.include_item_types.as_deref().is_some_and(|t| !t.is_empty()) && matches!(library_of(id).await?, Some((l, None)) if l.id == id) {
            query.recursive = Some(true);
        }
    }
    // Like Jellyfin, no parent, recursion, ids or filter (`HasFilters` makes the root a search): the user's root folders.
    // The Folders view (EnableFolderView) lists the libraries too, without the playlists folder.
    let folders = query.parent_id.as_deref().and_then(parse_id) == Some(folders_view_id());
    if folders || (query.parent_id.as_deref().and_then(parse_id).is_none() && query.recursive != Some(true) && query.ids.is_none() && !query.has_filters()) {
        let mut items = library_views(server_id(), Some(user.clone())).await?;
        if !folders {
            items.push(playlists_folder(&user, server_id()).await?);
        }
        let items: Vec<View> = items.into_iter().map(|v| v.shaped(&shape)).collect();
        let total_record_count = items.len() as u64;
        return Ok(Json(Listing::Roots(Page { items, total_record_count, start_index: 0, owner_id: None })).into_response().into());
    }
    if let Some(term) = searched(&query) {
        let (view, persons, found) = super::search::items(&user, &query, term, shape, server_id()).await?;
        return Ok(view.scope(|| persons.scope(|| Json(Listing::Found(found)).into_response())).into());
    }
    // As Jellyfin, ids also reach Live TV channels, which have their own table.
    // shortcut: ids mixing channels and items answer the channels only; merge the two if a client asks for both.
    if let Some(ids) = query.ids.as_deref() {
        let channels = Channel::query().filter(Channel::id.is_in(csv_ids(ids))).get().await?;
        if !channels.is_empty() {
            let total = channels.len() as u64;
            return Ok(super::live_tv::paged(channels, total, 0, &user, server_id(), true).await?.into_response().into());
        }
        let wanted: Vec<Uuid> = csv_ids(ids);
        if let Some(programs) = super::live_tv::program_page(&wanted, &user, server_id()).await? {
            return Ok(programs.into_response().into());
        }
    }
    if let Some((mut items, order, total_record_count)) = engine_page(&user, &query, &shape).await? {
        let start_index = query.start_index;
        let view = listing::view(&mut items, &user, server_id(), shape).await?;
        // `order` holds each index once, so every item is taken once, in the engine's order.
        let mut slots: Vec<Option<Item>> = items.into_iter().map(Some).collect();
        let ordered: Vec<ItemResource> = order.iter().filter_map(|&i| slots[i].take().map(ItemResource)).collect();
        // `Listing` is untagged, so `Page<ItemResource>` is the same JSON as its `Items` variant.
        return Ok(view.scope(|| Json(Page { items: ordered, total_record_count, start_index, owner_id: None }).into_response()).into());
    }
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let descending = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default()).first().is_some_and(|o| o == "Descending");
    let start_index = query.start_index;
    let items = order_by_sort(base, query.sort_by.as_deref(), query.sort_order.as_deref(), &user);
    // SortName settles ties, then the id, as the engine does, so that the pages never overlap.
    let items = listing::eager(items.order_by(if descending { col("sort_name").desc() } else { col("sort_name").asc() }).order_by(Item::id.asc()), &shape, &user);
    let mut items = match query.limit {
        Some(limit) => items.offset(start_index).limit(limit),
        None => items.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, query.limit, items.len()).await?;
    let view = listing::view(&mut items, &user, server_id(), shape).await?;
    let items = items.into_iter().map(ItemResource).collect();
    Ok(view.scope(|| Json(Listing::Items(Page { items, total_record_count, start_index, owner_id: None })).into_response()).into())
}

/// The engine's sort columns of a `SortBy` field; `None` for the fields only SQL orders by.
fn engine_sort(field: &str) -> Option<&'static [&'static str]> {
    Some(match field {
        "SortName" | "Name" => &["sort_name"],
        "DateCreated" => &["created_micros"],
        "PremiereDate" => &["year", "premiere_date"],
        "ProductionYear" => &["year"],
        "CommunityRating" => &["community_rating"],
        "CriticRating" => &["critic_rating"],
        "OfficialRating" => &["official_rating"],
        "Runtime" => &["runtime_seconds", "duration_ticks"],
        "IndexNumber" => &["index_number"],
        "ParentIndexNumber" => &["parent_index_number"],
        _ => return None,
    })
}

/// The page of `index` from the embedded engine, when it can filter, order and count the query: the engine returns the
/// keys and the total, and SQL loads the page's rows by key. `None` leaves the query to SQL.
/// Hashes the keys of `engine_page`: they are already random UUIDs, so a multiply-fold is enough and SipHash is wasted.
#[derive(Default)]
struct UuidHasher(u64);

impl UuidHasher {
    fn mix(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

impl std::hash::Hasher for UuidHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut block = [0u8; 8];
            block[..chunk.len()].copy_from_slice(chunk);
            self.mix(u64::from_le_bytes(block));
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.mix(n);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

async fn engine_page(user: &User, query: &ItemQuery, shape: &Shape) -> laravel::Result<Option<(Vec<Item>, Vec<usize>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    // Without a limit the whole list comes from the engine, which caps the window at its size.
    let limit = query.limit.unwrap_or(u64::MAX);
    let Some(conds) = engine_conditions(user, query).await? else { return Ok(None) };
    let fields = larafin_media_source::csv(query.sort_by.as_deref().unwrap_or_default());
    let orders = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default());
    let descending = |i: usize| orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
    let mut sorts = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        let Some(columns) = engine_sort(field) else { return Ok(None) };
        sorts.extend(columns.iter().map(|c| if descending(i) { col(*c).desc() } else { col(*c).asc() }));
    }
    sorts.push(if descending(0) { col("sort_name").desc() } else { col("sort_name").asc() });
    let Some((keys, hits_total)) = engine_keys(user, conds, sorts, query.start_index, limit).await? else { return Ok(None) };
    let start = query.start_index as usize;
    let total = if shape.total() { hits_total } else { (start + keys.len()) as u64 };
    let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
    let items = listing::eager(Item::query().filter(Item::id.is_in(keys)), shape, user).get().await?;
    // The rows stay in SQL's order; `order` lists their indices in the engine's order, and the rows it lacks are skipped.
    let mut slots = vec![usize::MAX; rank.len()];
    for (i, item) in items.iter().enumerate() { if let Some(&n) = rank.get(&item.id) { slots[n] = i } }
    let order = slots.into_iter().filter(|&i| i != usize::MAX).collect();
    Ok(Some((items, order, total)))
}

/// The keys of the items passing `conds` that `user` may read, in the order of `sorts`, from `start` for `limit`,
/// with the total: `None` when the engine isn't embedded.
pub(crate) async fn engine_keys(user: &User, conds: Vec<Condition>, sorts: Vec<db::Order>, start: u64, limit: u64) -> laravel::Result<Option<(Vec<Uuid>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    let mut conds = conds;
    // A restricted user's `visible` is added by `keys_without_playlists`, and it already holds the playlists `readable` checks.
    if !super::access::restricted(user) {
        conds.push(readable(user).await?);
    }
    keys_without_playlists(user, conds, sorts, start, limit).await
}

/// The playlists `user` may read: the open ones, and the user's own.
async fn readable(user: &User) -> laravel::Result<Condition> {
    let own = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).pluck(PlaylistUser::playlist_id).await?;
    let open = Item::kind.ne("Playlist") | Item::open_access.eq(true);
    Ok(if own.is_empty() { open } else { open | Item::id.is_in(own) })
}

/// The distinct values of `fields` among the items `user` may read that match `query`, counted by the engine; `None`
/// when the query or the engine can't count them, and SQL answers.
pub(crate) async fn engine_facets(user: &User, query: &ItemQuery, fields: &[&str]) -> laravel::Result<Option<BTreeMap<String, Vec<String>>>> {
    if query.search_term.is_some() || !crate::search::facets::counts() {
        return Ok(None);
    }
    let Some(mut conds) = engine_conditions(user, query).await? else { return Ok(None) };
    conds.push(if super::access::restricted(user) { visible_engine(user).await? } else { readable(user).await? });
    let search = conds.into_iter().fold(Item::search(""), |search, c| search.filter(c));
    crate::search::facets::facets(search, fields).await
}

/// `engine_keys` for a list that holds no playlist of its own; a restricted user's `visible` still applies.
pub(crate) async fn keys_without_playlists(user: &User, mut conds: Vec<Condition>, sorts: Vec<db::Order>, start: u64, limit: u64) -> laravel::Result<Option<(Vec<Uuid>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    if super::access::restricted(user) {
        conds.push(super::access::visible_engine(user).await?);
    }
    let search = conds.into_iter().fold(Item::search(""), |search, c| search.filter(c));
    let search = sorts.into_iter().fold(search, |search, order| search.order_by(order));
    let hits: Hits = serde_json::from_value(search.limit(start.saturating_add(limit)).raw().await?)?;
    Ok(Some((hits.keys.into_iter().skip(start as usize).collect(), hits.total)))
}

/// The rows of `query` among `keys`, in the order of `keys`; a key without a row is skipped.
pub(crate) async fn in_key_order(query: db::Builder<Item>, keys: Vec<Uuid>) -> laravel::Result<Vec<Item>> {
    let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
    let mut items = query.filter(Item::id.is_in(keys)).get().await?;
    items.sort_by_key(|item| rank.get(&item.id).copied().unwrap_or(usize::MAX));
    Ok(items)
}

/// Orders `items` by Jellyfin's `SortBy` and `SortOrder` lists; a later field takes the first order when SortOrder has fewer.
pub(crate) fn order_by_sort(mut items: db::Builder<Item>, sort_by: Option<&str>, sort_order: Option<&str>, user: &User) -> db::Builder<Item> {
    let orders = larafin_media_source::csv(sort_order.unwrap_or_default());
    let descending = |i: usize| orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
    for (i, field) in larafin_media_source::csv(sort_by.unwrap_or_default()).iter().enumerate() {
        if *field == "Random" {
            items = items.order_by(db::random());
        } else {
            for key in sort_keys(field, user) {
                items = items.order_by(if descending(i) { key.desc() } else { key.asc() });
            }
        }
    }
    items
}

/// What one of Jellyfin's `SortBy` fields orders by; an unknown field orders nothing.
fn sort_keys(field: &str, user: &User) -> Vec<db::Expr> {
    // A track's album is its parent; an album answers for itself.
    let album = |c: &str| db::table("items as up").select([col(format!("up.{c}"))]).filter(col("up.kind").eq("MusicAlbum") & (col("up.id").eq(col("items.id")) | col("up.id").eq(col("items.parent_id")))).limit(1).into_expr();
    let mine = |c: &str| db::table("user_item").select([col(c).max()]).filter(col("user_item.item_id").eq(col("items.id")) & col("user_item.user_id").eq(user.id)).into_expr();
    vec![match field {
        "SortName" | "Name" => col("sort_name").into_expr(),
        "DateCreated" => col("created_at").into_expr(),
        // Jellyfin dates an item without premiere by its year.
        "PremiereDate" => return vec![col("year").into_expr(), col("premiere_date").into_expr()],
        "ProductionYear" => col("year").into_expr(),
        "CommunityRating" => col("community_rating").into_expr(),
        "CriticRating" => col("critic_rating").into_expr(),
        "OfficialRating" => col("official_rating").into_expr(),
        // Jellyfin orders by exact ticks; the seconds stay first for items without them.
        "Runtime" => return vec![col("runtime_seconds").into_expr(), col("duration_ticks").into_expr()],
        "IndexNumber" => col("index_number").into_expr(),
        "ParentIndexNumber" => col("parent_index_number").into_expr(),
        "Artist" => col("artists->[0]").into_expr(),
        "Album" => album("sort_name"),
        "AlbumArtist" => album("album_artist_list->[0]"),
        // shortcut: plays recorded on an alternate version are not counted; join the versions if clients mind.
        "DatePlayed" => mine("last_played_at"),
        "PlayCount" => mine("play_count"),
        "IsFavoriteOrLiked" => mine("is_favorite"),
        _ => return Vec::new(),
    }]
}

/// `GET /items/{id}`: one item with its genres.
pub async fn show(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    let rules = crate::models::current_sort_rules().await?;
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    // Ids are UUIDs, unique across tables: the item is looked up first, the library and person only on a miss.
    let mut item = match listing::eager(Item::query(), &Shape::full(), &user).find(id).await? {
        Some(item) if may_see(&user, &item).await? => item,
        Some(_) => return Err(laravel::abort(404)),
        None => {
            if let Some((library, path)) = library_of(id).await?.filter(|(l, _)| library_allowed(&user, Some(l.id))) {
                let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await? as i64;
                return Ok(Json(Detail::Library(match path {
                    Some(path) => physical_folder(&library, &path, children, server_id(), &rules),
                    None => view(&library, children, server_id(), &rules),
                })).into_response().into());
            }
            if id == playlists_id() || id == user.id || id == playlists_view_id(&user) {
                return Ok(Json(Detail::Library(playlists_folder(&user, server_id()).await?)).into_response().into());
            }
            if let Some(live) = live_tv_view(user.clone(), server_id()).await?.filter(|v| v.base.id.to_string() == id.simple().to_string()) {
                return Ok(Json(Detail::Library(live)).into_response().into());
            }
            if let Some(channel) = Channel::find(id).await? {
                return Ok(super::live_tv::one(channel, &user, server_id()).await?.into_response().into());
            }
            // Same answer and same live TV access as `/LiveTv/Programs/{id}`.
            if let Some(program) = Program::find(id).await? {
                return Ok(super::live_tv::one_program(program, &user, server_id()).await?.into_response().into());
            }
            if let Some(mut person) = Person::find(id).await? {
                // Jellyfin refreshes a person's detail on demand; a failed TMDB call must not fail the detail.
                if let Err(e) = super::metadata::refresh_person(&mut person, laravel::config().section::<Tmdb>()).await {
                    tracing::warn!(person = person.name, error = ?e, "TMDB person refresh failed");
                }
                // The client shows a section per kind with a non-zero count.
                let visible = super::access::visible(&user).await?;
                let of_kind = |kind: &str| Item::query().filter(Item::kind.eq(kind) & Item::people.exists_where(Person::id.eq(id)) & visible.clone());
                let view = PersonView { server_id: server_id().to_owned(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
                let detail = PersonDetail { person: PersonResource(person), movie_count: of_kind("Movie").count().await?, series_count: of_kind("Series").count().await?, episode_count: of_kind("Episode").count().await? };
                return Ok(view.scope(|| Json(Detail::Person(detail)).into_response()).into());
            }
            let year = super::extras::visible_year(&user, id).await?.or_abort(404)?;
            return Ok(Json(Detail::Year(super::extras::year_resource(year, server_id()))).into_response().into());
        }
    };
    let deletable = super::deletion::can_delete(&user, &item).await?;
    let mut view = listing::view(std::slice::from_mut(&mut item), &user, server_id(), Shape::full()).await?;
    view.culture = resources::culture(&request).await?;
    view.detail = true;
    if deletable {
        view.deletable.insert(item.id);
    }
    let media = if item.media_data().is_some() {
        let versions = super::versions::loaded(&item);
        let mut sources: Vec<larafin_media_source::MediaSourceJson> = versions.iter().map(|v| resources::listed_media_source(v, &view.culture)).collect();
        crate::jellyfin::tracks::with(&item, &view.config, item.user_data.try_loaded().and_then(Option::as_ref), item.series.try_loaded().and_then(Option::as_ref).or_else(|| item.owner.try_loaded().and_then(Option::as_ref)), &mut sources);
        if user.is_admin {
            sources.iter_mut().zip(&versions).for_each(|(s, v)| s.path = resources::server_path(v));
        }
        Some(MediaDetail { media_source_count: (sources.len() != 1).then_some(sources.len()), media_sources: sources })
    } else {
        None
    };
    Ok(view.scope(|| Json(Detail::Item(Box::new(ItemDetail { item: ItemResource(item), media }))).into_response()).into())
}

/// `GET /users/{user_id}/items/{id}`: the user comes from the token, not the path.
pub async fn show_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    show(user, Query(UserChoice::default()), Params(id), request).await
}

/// What the embedded engine answers for a search: the keys of the page and the matches in all.
#[derive(Deserialize)]
struct Hits {
    keys: Vec<Uuid>,
    total: u64,
}

#[derive(db::FromRow)]
struct LibraryCount {
    library_id: Uuid,
    children: i64,
}

#[derive(db::FromRow)]
struct KindCount {
    kind: String,
    total: i64,
}

#[cfg(test)]
mod tests {
    use std::hash::BuildHasher;

    use super::*;

    #[test]
    fn uuid_hasher_spreads_keys() {
        let build = BuildHasherDefault::<UuidHasher>::default();
        let keys: Vec<Uuid> = (1..=2u128).map(Uuid::from_u128).chain([Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef)]).collect();
        let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
        assert_eq!(rank.get(&Uuid::from_u128(1)), Some(&0));
        assert_eq!(rank.get(&Uuid::from_u128(2)), Some(&1));
        assert_eq!(rank.get(&keys[2]), Some(&2));
        let hashes: std::collections::HashSet<u64> = (0..10_000u128).map(|n| build.hash_one(Uuid::from_u128(n))).collect();
        assert_eq!(hashes.len(), 10_000);
    }
}
