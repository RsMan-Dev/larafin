use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::db::{self, Condition, IntoExpr, col};
use laravel::stream::{StreamExt, TryStreamExt};
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::browse::{PersonView, favorite_names};
use crate::jellyfin::defaults;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::base_item::{BaseItem, extends};
use crate::jellyfin::item_attributes::ItemView;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::{self, csv_ids, parse_id};
use crate::jellyfin::scoped::Scoped;
use crate::models::{Channel, Genre, Item, Library, Person, PlaylistEntry, Program, SeriesProgress, Text, Trailer, TunerHost, User, UserItem};
pub(crate) use crate::jellyfin::api::access::{find_visible, library_allowed, may_see, restricted, user_item, visible, with_languages};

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
    media_sources: Vec<resources::MediaSourceJson>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ItemDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<Item>")]
    item: Item,
    #[serde(flatten)]
    media: Option<MediaDetail>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PersonDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<Person>")]
    person: Person,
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
    Items(Page),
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
    genres: Option<String>,
    tags: Option<String>,
    ids: Option<String>,
    studios: Option<String>,
    studio_ids: Option<String>,
    is_favorite: Option<bool>,
    is_played: Option<bool>,
    is_locked: Option<bool>,
    filters: Option<String>,
    #[serde(default)]
    recursive: bool,
    pub(crate) sort_by: Option<String>,
    pub(crate) sort_order: Option<String>,
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
    pub(crate) media_types: Option<String>,
    pub(crate) exclude_item_types: Option<String>,
    #[serde(default = "defaults::yes")]
    group_items: bool,
    person_ids: Option<String>,
    artist_ids: Option<String>,
    album_artist_ids: Option<String>,
    contributing_artist_ids: Option<String>,
    album_ids: Option<String>,
    artists: Option<String>,
    audio_languages: Option<String>,
    subtitle_languages: Option<String>,
    name_starts_with: Option<String>,
    name_starts_with_or_greater: Option<String>,
    name_less_than: Option<String>,
    years: Option<String>,
    exclude_item_ids: Option<String>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
}

/// As the request without parameters: `GroupItems` defaults to true, as its serde default.
impl Default for ItemQuery {
    fn default() -> Self {
        Self { parent_id: None, include_item_types: None, search_term: None, genres: None, tags: None, ids: None, studios: None, studio_ids: None, is_favorite: None, is_played: None, is_locked: None, filters: None, recursive: false,
            sort_by: None, sort_order: None, start_index: 0, limit: None, media_types: None, exclude_item_types: None, group_items: true, person_ids: None, artist_ids: None, album_artist_ids: None,
            contributing_artist_ids: None, album_ids: None, artists: None, audio_languages: None, subtitle_languages: None, name_starts_with: None, name_starts_with_or_greater: None, name_less_than: None,
            years: None, exclude_item_ids: None, is_movie: None, is_series: None }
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
    }

    /// The favorite flag the query asks for, if any, and the query without it: a favorite is kept on a person, genre or
    /// studio, not on the items they carry, so `conditions` must not see it.
    pub(crate) fn take_favorite(&self) -> (Option<bool>, Self) {
        let favorite = self.is_favorite.or(resources::csv(self.filters.as_deref().unwrap_or_default()).iter().any(|f| f == "IsFavorite").then_some(true));
        let filters = self.filters.as_deref().map(|f| resources::csv(f).into_iter().filter(|t| t != "IsFavorite").collect::<Vec<_>>().join(","));
        (favorite, Self { is_favorite: None, filters, ..self.clone() })
    }
}

/// A library as Jellyfin's `CollectionFolder`, under the user's root.
pub(crate) fn view(library: &Library, children: i64, server_id: &str) -> View {
    let folder = folder(library.id.simple().to_string(), &library.name, "CollectionFolder", Some(library.kind.as_str()).filter(|k| !k.is_empty()), library.created_at.to_string(), children, server_id);
    View { parent_id: Some(Some(super::extras::root_id())), etag: Some(crate::jellyfin::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// The physical folder of a library path, as Jellyfin's `Folder` an item's `ParentId` names.
fn physical_folder(library: &Library, path: &str, children: i64, server_id: &str) -> View {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    let folder = folder(crate::jellyfin::name_id::folder_id(path).simple().to_string(), name, "Folder", None, library.created_at.to_string(), children, server_id);
    View { etag: Some(crate::jellyfin::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// A folder of the user's root: a library, the playlists folder, or the root itself.
pub(crate) fn folder(id: String, name: &str, kind: &'static str, collection_type: Option<&str>, created_at: String, children: i64, server_id: &str) -> View {
    let user_data = resources::UserDataResource::untouched(id.clone(), parse_id(&id).unwrap_or_default());
    let base = BaseItem { location_type: Some("FileSystem"), user_data: Some(user_data), child_count: Some(children.max(0) as u64),
        ..BaseItem::new(kind, id.clone(), name.to_owned(), server_id.to_owned(), "Unknown") };
    View {
        base,
        date_created: Some(created_at),
        date_last_media_added: Some(resources::NEVER),
        sort_name: Some(Item::sort_key(name)),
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
pub async fn views(server: Section<Server>) -> laravel::Result<Json<Page<View>>> {
    let items: Vec<View> = library_views(&server.id, None).await?.into_iter().map(View::without_user).collect();
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// `GET /UserViews`: one entry per library the user may open, the grouped libraries merged by kind.
pub async fn user_views(Authenticated(user): Authenticated<User>, server: Section<Server>) -> laravel::Result<Json<Page<View>>> {
    // Independent reads, pipelined on the connection: one round trip for all of them.
    let (mut items, groups, kinds, live) = tokio::try_join!(
        library_views(&server.id, Some(user.clone())),
        grouped(user.clone()),
        kind_counts(user.clone()),
        live_tv_view(user.clone(), &server.id),
    )?;
    let boxsets = kinds.get("BoxSet").is_some_and(|n| *n > 0);
    let playlists = kinds.get("Playlist").copied().unwrap_or(0);
    let libraries = items.len() as i64;
    let mut merged = Vec::new();
    for (kind, id, members) in groups {
        let members: Vec<String> = members.iter().map(|l| l.simple().to_string()).collect();
        let children = items.iter().filter(|v| members.contains(&v.base.id.to_string())).filter_map(|v| v.base.child_count).sum::<u64>();
        items.retain(|v| !members.contains(&v.base.id.to_string()));
        merged.push(folder(id.simple().to_string(), group_name(&kind), "UserView", Some(kind.as_str()), user.created_at.to_string(), children as i64, &server.id));
    }
    // As Jellyfin 12, the collections and playlists views show once the user can see one of their items.
    items.retain(|v| boxsets || v.collection_type.as_deref() != Some("boxsets"));
    let playlists = (playlists > 0).then(|| folder(playlists_view_id(&user).simple().to_string(), "Playlists", "UserView", Some("playlists"), user.created_at.to_string(), playlists, &server.id));
    let folders = crate::jellyfin::access::saved("system")["EnableFolderView"].as_bool().unwrap_or(false)
        .then(|| folder(folders_view_id().simple().to_string(), "Folders", "UserView", Some("folders"), user.created_at.to_string(), libraries, &server.id));
    let extra = merged.into_iter().map(Some).chain([live, playlists, folders]).flatten();
    for view in extra {
        items.insert(items.partition_point(|v| v.sort_name < view.sort_name), view);
    }
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// Jellyfin's internal Live TV folder: a view for the users with Live TV access, once a tuner exists.
async fn live_tv_view(user: User, server_id: &str) -> laravel::Result<Option<View>> {
    let first = TunerHost::query().order_by(TunerHost::created_at).first().await?;
    let Some(tuner) = first.filter(|_| resources::policy(&user).enable_live_tv_access) else { return Ok(None) };
    let id = crate::jellyfin::name_id::name_id("UserView", "livetv").simple().to_string();
    let name = crate::jellyfin::strings::server("HeaderLiveTV", &[]).await?;
    Ok(Some(folder(id, &name, "UserView", Some("livetv"), crate::jellyfin::item_attributes::ticks_text(&tuner.created_at), 0, server_id)))
}

/// The visible BoxSets and Playlists of the user, counted by kind in one query.
async fn kind_counts(user: User) -> laravel::Result<HashMap<String, i64>> {
    let rows: Vec<KindCount> = db::table("items").select(("kind", col("*").count().alias("total"))).filter(Item::kind.is_in(["BoxSet", "Playlist"]) & visible(&user).await?).group_by(["kind"]).get().await?;
    Ok(rows.into_iter().map(|r| (r.kind, r.total)).collect())
}

async fn libraries_by_name() -> laravel::Result<Vec<Library>> {
    Library::query().order_by(Library::name).get().await
}

/// The number of top-level children per library: the model query has no group_by or aggregate select.
async fn library_children() -> laravel::Result<HashMap<Uuid, i64>> {
    Ok(db::table("items")
        .select(("library_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_null() & col("owner_id").is_null() & !col("library_id").is_null())
        .group_by(["library_id"])
        .get::<LibraryCount>()
        .await?
        .into_iter()
        .map(|c| (c.library_id, c.children))
        .collect())
}

/// One `CollectionFolder` per library, by name.
async fn library_views(server_id: &str, user: Option<User>) -> laravel::Result<Vec<View>> {
    let (mut libraries, counts) = tokio::try_join!(libraries_by_name(), library_children())?;
    libraries.retain(|l| user.as_ref().is_none_or(|u| library_allowed(u, Some(l.id))));
    // One cover read per library, pipelined together rather than one after another.
    let ids: Vec<Uuid> = libraries.iter().map(|l| l.id).collect();
    let covers = laravel::stream::iter(ids.clone().into_iter().map(super::images::cover)).buffered(ids.len().max(1)).try_collect::<Vec<_>>().await?;
    Ok(libraries.iter().zip(covers).map(|(library, cover)| {
        let mut folder = view(library, counts.get(&library.id).copied().unwrap_or(0), server_id);
        if let Some(cover) = cover {
            folder.base.image_tags = Some([(Text::borrowed("Primary"), resources::image_tag(&cover))].into_iter().collect());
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
    let children = Item::query().filter(Item::kind.eq("Playlist") & visible(user).await?).count().await?;
    let id = playlists_id().simple().to_string();
    Ok(View { parent_id: Some(Some(super::extras::root_id())), ..folder(id, "Playlists", "ManualPlaylistsFolder", Some("playlists"), user.created_at.to_string(), children as i64, server_id) })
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

/// The user's filters as conditions on items, one per clause.
pub(crate) async fn conditions(user: &User, query: &ItemQuery) -> laravel::Result<Vec<Condition>> {
    let parent = match query.parent_id.as_deref().and_then(parse_id) {
        Some(id) => Some(parent_of(id).await?),
        None => None,
    };
    conditions_with(user, query, parent).await
}

/// `conditions` with the parent already read by `parent_of`.
pub(crate) async fn conditions_with(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<Vec<Condition>> {
    let mut conds = vec![Item::primary_version_id.is_null(), visible(user).await?];
    // As Jellyfin, extras have no top parent so only a query by ids reaches them.
    if query.ids.is_none() {
        conds.push(Item::owner_id.is_null());
        if query.parent_id.is_none() && let Some(boxsets) = super::access::listed_boxsets(user) {
            conds.push(boxsets);
        }
    }
    if let Some(Parent { id, special, library }) = parent {
        let recursive = query.recursive;
        let (boxset, playlist) = (special.iter().any(|k| k == "BoxSet"), special.iter().any(|k| k == "Playlist"));
        let library = library.map(|(l, _)| l.id);
        // A merged view of GroupedFolders lists the items of its libraries, as its library alone would.
        if let Some((_, _, members)) = grouped(user.clone()).await?.into_iter().find(|g| g.1 == id) {
            conds.push(Item::library_id.is_in(members));
            if !recursive {
                conds.push(Item::parent_id.is_null());
            }
        } else {
            conds.push(match (library, recursive) {
                // The playlists folder, also by the user's id it carried before.
                _ if id == playlists_id() || id == user.id || id == playlists_view_id(user) => Item::kind.eq("Playlist"),
                _ if boxset => Item::id.is_in(db::table("collection_item").select(["item_id"]).filter(col("collection_id").eq(id))),
                _ if playlist => Item::id.is_in(PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(id)).select_column(PlaylistEntry::item_id)),
                // Jellyfin lists under a library the collections holding one of its items.
                // shortcut: a physical folder of a library with several paths lists the whole library, split by path if one asks.
                (Some(id), true) => Item::library_id.eq(id)
                    | Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").is_in(Item::query().filter(Item::library_id.eq(id)).select_column(Item::id)))),
                (Some(id), false) => Item::library_id.eq(id) & Item::parent_id.is_null(),
                (None, true) => Item::parent_id.eq(id) | Item::series_id.eq(id),
                (None, false) => Item::parent_id.eq(id),
            });
        }
    }
    if let Some(kinds) = query.include_item_types.as_deref() {
        conds.push(Item::kind.is_in(resources::csv(kinds)));
    }
    if let Some(kinds) = query.exclude_item_types.as_deref() {
        conds.push(Item::kind.is_not_in(resources::csv(kinds)));
    }
    if let Some(types) = query.media_types.as_deref().filter(|t| !t.is_empty()) {
        // Only movies and episodes carry a media type here, and it is Video.
        let video = resources::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video"));
        conds.push(Item::kind.is_in(if video { vec!["Movie", "Episode", "Video", "MusicVideo"] } else { Vec::new() }));
    }
    if let Some(term) = searched(query) {
        // shortcut: dedicated engines return at most 1000 keys, raise with .limit() if a term can match more.
        let mut found = Item::search(Item::search_key(term)).keys().await?;
        // As 12.4's provider, the sort name also matches when it holds the term's sort shape ("a martinez" as "martinez");
        // read apart so that an empty match leaves the filtered query nothing to scan.
        let shape = Item::sort_key(term);
        if !shape.is_empty() {
            found.extend(Item::query().filter(Item::sort_name.contains(shape)).pluck(Item::id).await?);
        }
        conds.push(Item::id.is_in(found));
    }
    if let Some(ids) = query.person_ids.as_deref() {
        conds.push(Item::people.exists_where(Person::id.is_in(csv_ids(ids))));
    }
    // Artists are named on the tracks and albums; the ids are those of the MusicArtist items.
    if let Some(ids) = query.artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_artist(&names) | with_album_artist(&names));
    }
    if let Some(ids) = query.contributing_artist_ids.as_deref() {
        conds.push(with_artist(&artist_names(ids).await?));
    }
    if let Some(ids) = query.album_artist_ids.as_deref() {
        conds.push(with_album_artist(&artist_names(ids).await?));
    }
    if let Some(names) = query.artists.as_deref() {
        conds.push(with_artist(&names.split('|').map(String::from).collect::<Vec<_>>()));
    }
    if let Some(ids) = query.album_ids.as_deref() {
        conds.push(Item::parent_id.is_in(csv_ids(ids)));
    }
    if let Some(genres) = query.genres.as_deref() {
        conds.push(Item::genres.exists_where(Genre::name.is_in(genres.split('|').map(String::from).collect::<Vec<_>>())));
    }
    // Jellyfin matches the item's own tags by CleanValue, not those it inherits.
    if let Some(tags) = query.tags.as_deref() {
        conds.push(tags.split('|').map(|t| Item::clean_tags.json_contains(Item::search_key(t))).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new())));
    }
    let mut studios: Vec<String> = query.studios.as_deref().map(|s| s.split('|').map(String::from).collect()).unwrap_or_default();
    if let Some(ids) = query.studio_ids.as_deref() {
        let wanted = resources::csv(ids);
        studios.extend(crate::jellyfin::api::browse::all_studio_names().await?.into_iter().filter(|n| wanted.contains(&resources::studio_id(n))));
    }
    if query.studios.is_some() || query.studio_ids.is_some() {
        conds.push(studios.iter().map(|n| Item::studios.json_contains(n.as_str())).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new())));
    }
    if let Some(ids) = query.ids.as_deref() {
        conds.push(Item::id.is_in(csv_ids(ids)));
    }
    if let Some(ids) = query.exclude_item_ids.as_deref() {
        conds.push(Item::id.is_not_in(csv_ids(ids)));
    }
    if let Some(prefix) = query.name_starts_with.as_deref() {
        conds.push(Item::sort_name.starts_with(Item::sort_filter(prefix)) | Item::sort_name.starts_with(prefix.to_lowercase()));
    }
    // Jellyfin compares these bounds, normalized as its SortName, with that SortName.
    if let Some(bound) = query.name_starts_with_or_greater.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.ge(Item::sort_filter(bound)));
    }
    if let Some(bound) = query.name_less_than.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.lt(Item::sort_filter(bound)));
    }
    if let Some(list) = query.years.as_deref() {
        conds.push(Item::year.is_in(resources::csv(list).iter().filter_map(|y| y.parse().ok()).collect::<Vec<i32>>()));
    }
    // As Jellyfin, these flags describe programmes: other items are neither, unless a movie query asks for movies.
    let types = query.include_item_types.as_deref().unwrap_or("");
    let movie_types = resources::csv(types).iter().any(|t| t == "Movie" || t == "Trailer");
    if query.is_series == Some(true) || (query.is_movie == Some(true) && !types.is_empty() && !movie_types) {
        conds.push(Item::id.is_in(Vec::<Uuid>::new()));
    }
    if let Some(list) = query.audio_languages.as_deref() {
        conds.push(with_languages("Audio", list).await?);
    }
    if let Some(list) = query.subtitle_languages.as_deref() {
        conds.push(with_languages("Subtitle", list).await?);
    }
    if let Some(locked) = query.is_locked {
        conds.push(Item::lock_data.eq(locked));
    }
    let mut flags = resources::csv(query.filters.as_deref().unwrap_or_default());
    match query.is_favorite {
        Some(true) => flags.push("IsFavorite".to_owned()),
        Some(false) => conds.push(!user_item(user, UserItem::is_favorite.eq(true))),
        None => {}
    }
    if let Some(played) = query.is_played {
        flags.push(if played { "IsPlayed" } else { "IsUnplayed" }.to_owned());
    }
    for flag in flags {
        let flag = flag.as_str();
        conds.push(match flag {
            "IsFavorite" => user_item(user, UserItem::is_favorite.eq(true)),
            "IsPlayed" => user_item(user, UserItem::played.eq(true)),
            "IsUnplayed" => !user_item(user, UserItem::played.eq(true)),
            "IsResumable" => user_item(user, UserItem::position_ms.gt(0)),
            _ => continue,
        });
    }
    Ok(conds)
}

/// The names of the music artists with these ids.
async fn artist_names(ids: &str) -> laravel::Result<Vec<String>> {
    let ids: Vec<Uuid> = csv_ids(ids);
    Item::query().filter(Item::kind.eq("MusicArtist") & Item::id.is_in(ids)).pluck(Item::name).await
}

/// Items whose artists include one of these names; none when the list is empty.
fn with_artist(names: &[String]) -> Condition {
    names.iter().map(|n| Item::artists.json_contains(n.as_str())).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()))
}

/// The albums of these artists, and their tracks; an album not migrated yet has its `artists` as album artists.
fn with_album_artist(names: &[String]) -> Condition {
    let own = names.iter().map(|n| Item::album_artist_list.json_contains(n.as_str()) | (Item::album_artist_list.is_null() & Item::artists.json_contains(n.as_str()))).reduce(|a, b| a | b);
    let own = own.unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()));
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & own).select_column(Item::id);
    Item::id.is_in(albums.clone()) | Item::parent_id.is_in(albums)
}

/// `GET /items`: a filtered, sorted page of items.
/// TrailersController: the items listing restricted to trailers.
pub async fn trailers(user: Authenticated<User>, Query(mut query): Query<ItemQuery>, shape: Query<Shape>, server: Section<Server>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    query.include_item_types = Some("Trailer".into());
    index(user, Query(query), shape, server).await
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    if query.include_item_types.as_deref() == Some("TvChannel") {
        return Ok(super::live_tv::channel_page(&user, query.start_index, query.limit, None, &server.id).await?.into_response().into());
    }
    // Like Jellyfin, no parent, recursion, ids or filter (`HasFilters` makes the root a search): the user's root folders.
    // The Folders view (EnableFolderView) lists the libraries too, without the playlists folder.
    let folders = query.parent_id.as_deref().and_then(parse_id) == Some(folders_view_id());
    if folders || (query.parent_id.as_deref().and_then(parse_id).is_none() && !query.recursive && query.ids.is_none() && !query.has_filters()) {
        let mut items = library_views(&server.id, Some(user.clone())).await?;
        if !folders {
            items.push(playlists_folder(&user, &server.id).await?);
        }
        let items: Vec<View> = items.into_iter().map(|v| v.shaped(&shape)).collect();
        let total_record_count = items.len() as u64;
        return Ok(Json(Listing::Roots(Page { items, total_record_count, start_index: 0, owner_id: None })).into_response().into());
    }
    if let Some(term) = searched(&query) {
        let (view, persons, found) = super::search::items(&user, &query, term, shape, &server.id).await?;
        return Ok(view.scope(|| persons.scope(|| Json(Listing::Found(found)).into_response())).into());
    }
    // As Jellyfin, ids also reach Live TV channels, which have their own table.
    // shortcut: ids mixing channels and items answer the channels only; merge the two if a client asks for both.
    if let Some(ids) = query.ids.as_deref() {
        let channels = Channel::query().filter(Channel::id.is_in(csv_ids(ids))).get().await?;
        if !channels.is_empty() {
            let total = channels.len() as u64;
            return Ok(super::live_tv::paged(channels, total, 0, &user, &server.id).await?.into_response().into());
        }
        let wanted: Vec<Uuid> = csv_ids(ids);
        if let Some(programs) = super::live_tv::program_page(&wanted, &user, &server.id).await? {
            return Ok(programs.into_response().into());
        }
    }
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let fields = resources::csv(query.sort_by.as_deref().unwrap_or_default());
    let orders = resources::csv(query.sort_order.as_deref().unwrap_or_default());
    // Jellyfin's later sort fields take the first order when SortOrder has fewer.
    let descending = |i: usize| orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
    let start_index = query.start_index;
    let mut items = base;
    for (i, field) in fields.iter().enumerate() {
        if *field == "Random" {
            items = items.order_by(db::random());
        } else {
            for key in sort_keys(field, &user) {
                items = items.order_by(if descending(i) { key.desc() } else { key.asc() });
            }
        }
    }
    // SortName settles ties.
    let items = listing::eager(items.order_by(if descending(0) { col("sort_name").desc() } else { col("sort_name").asc() }), &shape, &user);
    let mut items = match query.limit {
        Some(limit) => items.offset(start_index).limit(limit),
        None => items.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, query.limit, items.len()).await?;
    let view = listing::view(&mut items, &user, &server.id, shape).await?;
    Ok(view.scope(|| Json(Listing::Items(Page { items, total_record_count, start_index, owner_id: None })).into_response()).into())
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
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    let id = parse_id(&id).or_abort(404)?;
    // Ids are UUIDs, unique across tables: the item is looked up first, the library and person only on a miss.
    let mut item = match listing::eager(Item::query(), &Shape::full(), &user).find(id).await? {
        Some(item) if may_see(&user, &item).await? => item,
        Some(_) => return Err(laravel::abort(404)),
        None => {
            if let Some((library, path)) = library_of(id).await?.filter(|(l, _)| library_allowed(&user, Some(l.id))) {
                let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await? as i64;
                return Ok(Json(Detail::Library(match path {
                    Some(path) => physical_folder(&library, &path, children, &server.id),
                    None => view(&library, children, &server.id),
                })).into_response().into());
            }
            if id == playlists_id() || id == user.id || id == playlists_view_id(&user) {
                return Ok(Json(Detail::Library(playlists_folder(&user, &server.id).await?)).into_response().into());
            }
            if let Some(live) = live_tv_view(user.clone(), &server.id).await?.filter(|v| v.base.id.to_string() == id.simple().to_string()) {
                return Ok(Json(Detail::Library(live)).into_response().into());
            }
            if let Some(channel) = Channel::find(id).await? {
                return Ok(super::live_tv::one(&channel, &user, &server.id).await?.into_response().into());
            }
            // Same answer and same live TV access as `/LiveTv/Programs/{id}`.
            if let Some(program) = Program::find(id).await? {
                return Ok(super::live_tv::one_program(&program, &user, &server.id).await?.into_response().into());
            }
            if let Some(person) = Person::find(id).await? {
                // The client shows a section per kind with a non-zero count.
                let visible = super::access::visible(&user).await?;
                let of_kind = |kind: &str| Item::query().filter(Item::kind.eq(kind) & Item::people.exists_where(Person::id.eq(id)) & visible.clone());
                let view = PersonView { server_id: server.id.clone(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
                let detail = PersonDetail { person, movie_count: of_kind("Movie").count().await?, series_count: of_kind("Series").count().await?, episode_count: of_kind("Episode").count().await? };
                return Ok(view.scope(|| Json(Detail::Person(detail)).into_response()).into());
            }
            // A year's id is a hash of its name, so the years are matched one by one.
            let year = super::extras::visible_years(&user).await?.into_iter().find(|y| crate::jellyfin::name_id::name_id("Year", &y.to_string()) == id);
            return Ok(Json(Detail::Year(super::extras::year_resource(year.or_abort(404)?, &server.id))).into_response().into());
        }
    };
    // Independent reads: the deletion check takes its own copy, as the view borrows the item mutably.
    let probe = item.clone();
    let (deletable, mut view) = tokio::try_join!(super::deletion::can_delete(&user, &probe), listing::view(std::slice::from_mut(&mut item), &user, &server.id, Shape::full()))?;
    view.culture = resources::culture(&request).await?;
    view.detail = true;
    if deletable {
        view.deletable.insert(item.id);
    }
    let media = if item.media_data().is_some() {
        let versions = super::versions::loaded(&item);
        let mut sources: Vec<resources::MediaSourceJson> = versions.iter().map(|v| resources::listed_media_source(v, &view.culture)).collect();
        crate::jellyfin::tracks::with(&item, &view.config, item.user_data.try_loaded().and_then(Option::as_ref), item.series.try_loaded().and_then(Option::as_ref).or_else(|| item.owner.try_loaded().and_then(Option::as_ref)), &mut sources);
        if user.is_admin {
            sources.iter_mut().zip(&versions).for_each(|(s, v)| s.path = resources::server_path(v));
        }
        Some(MediaDetail { media_source_count: (sources.len() != 1).then_some(sources.len()), media_sources: sources })
    } else {
        None
    };
    Ok(view.scope(|| Json(Detail::Item(Box::new(ItemDetail { item, media }))).into_response()).into())
}

/// `GET /users/{user_id}/items/{id}`: the user comes from the token, not the path.
pub async fn show_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, server: Section<Server>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    show(user, Params(id), server, request).await
}

/// `GET /items/latest`, as Jellyfin 12.4: the newest videos under the parent, else under the user's first library not
/// excluded from Latest, which picks the rule: a TV library gives one entry per series (`latest_shows`), a movie library
/// the newest versions, no library both. Episodes of one series then show as the series, counted in ChildCount.
pub async fn latest(Authenticated(user): Authenticated<User>, Query(mut query): Query<ItemQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    let config = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
    if config.hide_played_in_latest {
        query.is_played = query.is_played.or(Some(false));
    }
    query.recursive = true;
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
    let mut conds = conditions_with(&user, &query, parent).await?;
    if query.include_item_types.is_none() {
        conds.push(Item::kind.is_in(["Movie", "Episode", "Video", "MusicVideo", "Trailer"]));
    }
    let kind = if has_parent {
        parent_kind
    } else {
        let excluded: Vec<Uuid> = config.latest_items_excludes.iter().filter_map(|id| parse_id(id)).collect();
        if !excluded.is_empty() {
            conds.push(Item::library_id.is_null() | Item::library_id.is_not_in(excluded.clone()));
        }
        let libraries = Library::query().order_by(Library::name).get().await?;
        libraries.into_iter().find(|l| library_allowed(&user, Some(l.id)) && !excluded.contains(&l.id)).map(|l| l.kind)
    };
    let base = conds.iter().cloned().fold(Item::query(), |q, c| q.filter(c));
    let newest = |q: db::Builder<Item>, n: usize| q.filter(Item::primary_version_id.is_null()).order_by(Item::created_at.desc()).order_by(Item::id.desc()).limit(n as u64).get();
    let found = match (grouped, kind.as_deref()) {
        (true, Some("tvshows")) => latest_shows(&user, &conds, limit).await?,
        (true, Some("movies" | "music")) => newest(base, limit).await?,
        (true, None) => {
            // Jellyfin's `SeriesName == null`; written on the kind so SQLite walks the created_at index, not every series_id null.
            let mut all = newest(base.clone().filter(Item::kind.ne("Episode") | Item::series_id.is_null()), limit).await?;
            all.extend(latest_shows(&user, &conds, limit).await?);
            all.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            all
        }
        _ => base.order_by(Item::created_at.desc()).order_by(Item::sort_name.desc()).order_by(Item::year.desc()).limit(limit as u64 * 2).get().await?,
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
    let mut view = listing::view(&mut items, &user, &server.id, shape).await?;
    view.grouped = counts;
    Ok(Scoped(view, items))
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
pub async fn resume(Authenticated(user): Authenticated<User>, server: Section<Server>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    // Every playable item here is a video: an audio or book row is empty.
    let videos = query.media_types.as_deref().is_none_or(|types| types.is_empty() || resources::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video")));
    if !videos {
        return Ok(Scoped(listing::view(&mut [], &user, &server.id, shape).await?, Page { items: Vec::<Item>::new(), total_record_count: 0, start_index: 0, owner_id: None }));
    }
    let types = |list: Option<&str>| resources::csv(list.unwrap_or_default());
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
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    let start = query.start_index as usize;
    let page: Vec<Uuid> = found.iter().skip(start).take(query.limit.map_or(usize::MAX, |l| l as usize)).map(|f| f.1).collect();
    let total_record_count = if shape.total() { found.len() } else { start + page.len() } as u64;
    let place: HashMap<Uuid, usize> = page.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut items = listing::eager(Item::query().filter(Item::id.is_in(&page)), &shape, &user).get().await?;
    items.sort_by_key(|e| place[&e.id]);
    let view = listing::view(&mut items, &user, &server.id, shape).await?;
    Ok(Scoped(view, Page { items, total_record_count, start_index: start as u64, owner_id: None }))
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
