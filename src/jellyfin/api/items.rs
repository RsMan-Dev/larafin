use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::browse::{Paged, PersonResource, favorite_names, person_with_data};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::{self, ItemResource, parse_id};
use crate::models::{Genre, Item, Library, Person, PlaylistEntry, PlaylistUser, SeriesProgress, TunerHost, User, UserItem};

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ViewUserData {
    playback_position_ticks: i64,
    play_count: i32,
    is_favorite: bool,
    played: bool,
    key: String,
    item_id: String,
}

/// A folder as Jellyfin's full `BaseItemDto`: a library, the user's root or playlists folder, a library's physical folder.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct View {
    id: String,
    name: String,
    server_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    channel_id: Option<String>,
    #[serde(rename = "Type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection_type: Option<String>,
    is_folder: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent_id: Option<Option<String>>, // Some(None): the root, whose empty parent Guid Jellyfin writes as null
    image_tags: HashMap<&'static str, String>,
    backdrop_image_tags: Vec<String>,
    image_blur_hashes: HashMap<&'static str, String>,
    location_type: &'static str,
    media_type: &'static str,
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
    child_count: Option<i64>,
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
    remote_trailers: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    studios: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taglines: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_ids: Option<HashMap<&'static str, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_data: Option<ViewUserData>,
}

impl View {
    /// `/Library/MediaFolders` has no user: no user data, play access nor child count.
    fn without_user(self) -> Self {
        Self { user_data: None, play_access: None, child_count: None, date_last_media_added: None, ..self }
    }

    /// What `Fields` asks for, as `DtoService` gates a folder's properties; the others are left out.
    fn shaped(self, shape: &Shape) -> Self {
        let has = |field: &str| shape.has(field);
        let mut view = self;
        view.etag = view.etag.filter(|_| has("Etag"));
        view.date_created = view.date_created.filter(|_| has("DateCreated"));
        view.date_last_media_added = view.date_last_media_added.filter(|_| has("DateLastMediaAdded"));
        view.chapters = view.chapters.filter(|_| has("Chapters"));
        view.sort_name = view.sort_name.filter(|_| has("SortName"));
        view.display_preferences_id = view.display_preferences_id.filter(|_| has("DisplayPreferencesId"));
        view.child_count = view.child_count.filter(|_| has("ChildCount"));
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
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    media_source_count: Option<usize>,
    media_sources: Vec<resources::MediaSourceResource>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemDetail {
    #[serde(flatten)]
    item: ItemResource,
    #[serde(flatten)]
    media: Option<MediaDetail>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PersonDetail {
    #[serde(flatten)]
    person: PersonResource,
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
}

/// What `GET /items/{id}` answers: a library, a person or an item.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Detail {
    Library(View),
    Person(PersonDetail),
    Item(ItemDetail),
    Year(super::extras::YearResource),
}

/// What `GET /items` answers: the user's root folders when nothing is asked under a parent, else a page of items.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Listing {
    Roots(Paged<View>),
    Items(Page),
    Found(Paged<super::search::Found>),
}

#[laravel::query]
#[derive(Clone, Default)]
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
    filters: Option<String>,
    recursive: Option<bool>,
    pub(crate) sort_by: Option<String>,
    pub(crate) sort_order: Option<String>,
    pub(crate) start_index: Option<u64>,
    pub(crate) limit: Option<u64>,
    pub(crate) media_types: Option<String>,
    pub(crate) exclude_item_types: Option<String>,
    group_items: Option<bool>,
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
            || self.is_favorite.is_some() || self.is_played.is_some() || self.is_movie.is_some() || self.is_series.is_some()
    }

    /// The favorite flag the query asks for, if any, and the query without it: a favorite is kept on a person, genre or
    /// studio, not on the items they carry, so `conditions` must not see it.
    pub(crate) fn take_favorite(&self) -> (Option<bool>, Self) {
        let favorite = self.is_favorite.or(self.filters.as_deref().unwrap_or_default().split(',').any(|f| f == "IsFavorite").then_some(true));
        let filters = self.filters.as_deref().map(|f| f.split(',').filter(|t| *t != "IsFavorite").collect::<Vec<_>>().join(","));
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
    View {
        date_created: Some(created_at),
        date_last_media_added: Some(resources::NEVER),
        sort_name: Some(Item::sort_key(name)),
        display_preferences_id: Some(id.clone()),
        chapters: Some([]),
        child_count: Some(children),
        can_delete: Some(false),
        can_download: Some(false),
        enable_media_source_display: Some(true),
        play_access: Some("Full"),
        local_trailer_count: Some(0),
        special_feature_count: Some(0),
        user_data: Some(ViewUserData { playback_position_ticks: 0, play_count: 0, is_favorite: false, played: false, key: id.clone(), item_id: id.clone() }),
        name: name.to_owned(),
        server_id: server_id.to_owned(),
        etag: Some(crate::jellyfin::name_id::etag(&id)),
        channel_id: None,
        kind,
        collection_type: collection_type.map(str::to_owned),
        is_folder: true,
        parent_id: None,
        image_tags: HashMap::new(),
        backdrop_image_tags: Vec::new(),
        image_blur_hashes: HashMap::new(),
        location_type: "FileSystem",
        media_type: "Unknown",
        lock_data: Some(false),
        locked_fields: Some([]),
        external_urls: Some([]),
        genres: Some([]),
        genre_items: Some([]),
        people: Some([]),
        remote_trailers: Some([]),
        studios: Some([]),
        taglines: Some([]),
        tags: Some([]),
        provider_ids: Some(HashMap::new()),
        id,
    }
}

/// `GET /Library/MediaFolders`: one entry per library.
pub async fn views(server: Section<Server>) -> laravel::Result<Json<Paged<View>>> {
    let items: Vec<View> = library_views(&server.id, None).await?.into_iter().map(View::without_user).collect();
    let total_record_count = items.len() as u64;
    Ok(Json(Paged { items, total_record_count, start_index: 0 }))
}

/// `GET /UserViews`: one entry per library the user may open.
pub async fn user_views(Authenticated(user): Authenticated<User>, server: Section<Server>) -> laravel::Result<Json<Paged<View>>> {
    let mut items = library_views(&server.id, Some(&user)).await?;
    if let Some(live) = live_tv_view(&user, &server.id).await? {
        items.insert(items.partition_point(|v| v.sort_name < live.sort_name), live);
    }
    let total_record_count = items.len() as u64;
    Ok(Json(Paged { items, total_record_count, start_index: 0 }))
}

/// Jellyfin's internal Live TV folder: a view for the users with Live TV access, once a tuner exists.
async fn live_tv_view(user: &User, server_id: &str) -> laravel::Result<Option<View>> {
    let first = TunerHost::query().order_by(TunerHost::created_at).first().await?;
    let Some(tuner) = first.filter(|_| resources::policy(user).enable_live_tv_access) else { return Ok(None) };
    let id = crate::jellyfin::name_id::name_id("UserView", "livetv").simple().to_string();
    Ok(Some(folder(id, "Live TV", "UserView", Some("livetv"), tuner.created_at.to_string(), 0, server_id)))
}

/// One `CollectionFolder` per library, by name.
async fn library_views(server_id: &str, user: Option<&User>) -> laravel::Result<Vec<View>> {
    let mut libraries = Library::query().order_by(Library::name).get().await?;
    libraries.retain(|l| user.is_none_or(|u| library_allowed(u, Some(l.id))));
    // The grouped count: the model query has no group_by or aggregate select.
    let counts: HashMap<Uuid, i64> = db::table("items")
        .select(("library_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_null() & col("owner_id").is_null() & !col("library_id").is_null())
        .group_by(["library_id"])
        .get::<LibraryCount>()
        .await?
        .into_iter()
        .map(|c| (c.library_id, c.children))
        .collect();
    Ok(libraries.iter().map(|l| view(l, counts.get(&l.id).copied().unwrap_or(0), server_id)).collect())
}

/// Jellyfin's id for its playlists folder under the default data path: `GetNewItemId("data\\playlists", PlaylistsFolder)`.
fn playlists_id() -> Uuid {
    crate::jellyfin::name_id::guid("Emby.Server.Implementations.Playlists.PlaylistsFolderdata\\playlists")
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

/// The user's filters as conditions on items, one per clause.
pub(crate) async fn conditions(user: &User, query: &ItemQuery) -> laravel::Result<Vec<Condition>> {
    let mut conds = vec![Item::primary_version_id.is_null(), visible(user).await?];
    // As Jellyfin, extras have no top parent so only a query by ids reaches them.
    if query.ids.is_none() {
        conds.push(Item::owner_id.is_null());
    }
    if let Some(id) = query.parent_id.as_deref().and_then(parse_id) {
        let recursive = query.recursive == Some(true);
        let boxset = Item::query().filter(Item::id.eq(id) & Item::kind.eq("BoxSet")).exists().await?;
        let playlist = Item::query().filter(Item::id.eq(id) & Item::kind.eq("Playlist")).exists().await?;
        let library = library_of(id).await?.map(|(l, _)| l.id);
        conds.push(match (library, recursive) {
            // The playlists folder, also by the user's id it carried before.
            _ if id == playlists_id() || id == user.id => Item::kind.eq("Playlist"),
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
    if let Some(kinds) = query.include_item_types.as_deref() {
        conds.push(Item::kind.is_in(kinds.split(',').map(str::trim).map(String::from).collect::<Vec<_>>()));
    }
    if let Some(kinds) = query.exclude_item_types.as_deref() {
        conds.push(Item::kind.is_not_in(kinds.split(',').map(str::trim).map(String::from).collect::<Vec<_>>()));
    }
    if let Some(types) = query.media_types.as_deref().filter(|t| !t.is_empty()) {
        // Only movies and episodes carry a media type here, and it is Video.
        let video = types.split(',').any(|t| t.eq_ignore_ascii_case("Video"));
        conds.push(Item::kind.is_in(if video { vec!["Movie", "Episode"] } else { Vec::new() }));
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
        conds.push(Item::people.exists_where(Person::id.is_in(ids.split(',').filter_map(parse_id).collect::<Vec<_>>())));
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
        conds.push(Item::parent_id.is_in(ids.split(',').filter_map(parse_id).collect::<Vec<Uuid>>()));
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
        let wanted: Vec<&str> = ids.split(',').collect();
        studios.extend(crate::jellyfin::api::browse::all_studio_names().await?.into_iter().filter(|n| wanted.contains(&resources::studio_id(n).as_str())));
    }
    if query.studios.is_some() || query.studio_ids.is_some() {
        conds.push(studios.iter().map(|n| Item::studios.json_contains(n.as_str())).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new())));
    }
    if let Some(ids) = query.ids.as_deref() {
        conds.push(Item::id.is_in(ids.split(',').filter_map(parse_id).collect::<Vec<Uuid>>()));
    }
    if let Some(ids) = query.exclude_item_ids.as_deref() {
        conds.push(Item::id.is_not_in(ids.split(',').filter_map(parse_id).collect::<Vec<Uuid>>()));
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
        conds.push(Item::year.is_in(list.split(',').filter_map(|y| y.trim().parse().ok()).collect::<Vec<i32>>()));
    }
    // As Jellyfin, these flags describe programmes: other items are neither, unless a movie query asks for movies.
    let types = query.include_item_types.as_deref().unwrap_or("");
    let movie_types = types.split(',').any(|t| t.trim() == "Movie" || t.trim() == "Trailer");
    if query.is_series == Some(true) || (query.is_movie == Some(true) && !types.is_empty() && !movie_types) {
        conds.push(Item::id.is_in(Vec::<Uuid>::new()));
    }
    if let Some(list) = query.audio_languages.as_deref() {
        conds.push(with_languages("Audio", list).await?);
    }
    if let Some(list) = query.subtitle_languages.as_deref() {
        conds.push(with_languages("Subtitle", list).await?);
    }
    let mut flags: Vec<&str> = query.filters.as_deref().unwrap_or_default().split(',').collect();
    match query.is_favorite {
        Some(true) => flags.push("IsFavorite"),
        Some(false) => conds.push(!user_item(user, UserItem::is_favorite.eq(true))),
        None => {}
    }
    if let Some(played) = query.is_played {
        flags.push(if played { "IsPlayed" } else { "IsUnplayed" });
    }
    for flag in flags {
        conds.push(match flag {
            "IsFavorite" => user_item(user, UserItem::is_favorite.eq(true)),
            "IsPlayed" => user_item(user, UserItem::played.eq(true)),
            "IsUnplayed" => !user_item(user, UserItem::played.eq(true)),
            "IsResumable" => user_item(user, UserItem::position_seconds.gt(0)),
            _ => continue,
        });
    }
    Ok(conds)
}

/// The names of the music artists with these ids.
async fn artist_names(ids: &str) -> laravel::Result<Vec<String>> {
    let ids: Vec<Uuid> = ids.split(',').filter_map(parse_id).collect();
    Item::query().filter(Item::kind.eq("MusicArtist") & Item::id.is_in(ids)).pluck(Item::name).await
}

/// Items whose artists include one of these names; none when the list is empty.
fn with_artist(names: &[String]) -> Condition {
    names.iter().map(|n| Item::artists.json_contains(n.as_str())).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()))
}

/// The albums of these artists, and their tracks.
fn with_album_artist(names: &[String]) -> Condition {
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & with_artist(names)).select_column(Item::id);
    Item::id.is_in(albums.clone()) | Item::parent_id.is_in(albums)
}

/// Playlists show only to their owner, the users they are shared with, or everyone when open.
pub(crate) async fn visible(user: &User) -> laravel::Result<Condition> {
    let own = || Item::id.is_in(PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).select_column(PlaylistUser::playlist_id));
    let mut cond = Item::kind.ne("Playlist") | Item::open_access.eq(true) | own();
    if let Some((blocked, ids)) = library_rule(user) {
        let in_library = || if blocked { Item::library_id.is_null() | Item::library_id.is_not_in(ids.clone()) } else { Item::library_id.is_null() | Item::library_id.is_in(ids.clone()) };
        // A BoxSet lives in the collections library: as Jellyfin, it shows when empty or when a member's library is open to the user.
        let members = db::table("collection_item").select(["collection_id"]);
        let boxset = Item::id.is_not_in(members.clone()) | Item::id.is_in(members.filter(col("item_id").is_in(Item::query().filter(in_library()).select_column(Item::id))));
        cond = cond & ((Item::kind.ne("BoxSet") & in_library()) | (Item::kind.eq("BoxSet") & boxset));
    }
    let Some(policy) = user.policy.as_ref() else { return Ok(cond) };
    let blocked = inherits_tag(&policy.blocked_tags);
    if let Some(blocked) = blocked.clone() {
        cond = cond & !blocked;
    }
    if let Some(allowed) = inherits_tag(&policy.allowed_tags) {
        // shortcut: Jellyfin lets the owner through on playlist-only queries; here the user's playlists always pass.
        cond = cond & (allowed | (Item::kind.eq("Playlist") & own()));
    }
    if let Some(rating) = rating_rule(policy).await? {
        if policy.max_parental_rating.is_some() {
            let allowed = match blocked {
                Some(blocked) => rating.clone() & !blocked,
                None => rating.clone(),
            };
            cond = cond & with_allowed_member(allowed);
        }
        cond = cond & rating;
    }
    Ok(cond)
}

/// BoxSet and Playlist `IsVisible` under a maximum rating: hidden when they have members and none passes `allowed`.
fn with_allowed_member(allowed: Condition) -> Condition {
    let ok = || Item::query().filter(allowed.clone()).select_column(Item::id);
    let boxsets = Item::kind.ne("BoxSet")
        | Item::id.is_not_in(db::table("collection_item").select(["collection_id"]))
        | Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").is_in(ok())));
    let playlists = Item::kind.ne("Playlist")
        | Item::id.is_not_in(PlaylistEntry::query().select_column(PlaylistEntry::playlist_id))
        | Item::id.is_in(PlaylistEntry::query().filter(PlaylistEntry::item_id.is_in(ok())).select_column(PlaylistEntry::playlist_id));
    boxsets & playlists
}

/// Kinds each `UnratedItem` covers, as Jellyfin's `GetBlockUnratedType`.
const UNRATED_KINDS: [(&str, &[&str]); 5] = [
    ("Movie", &["Movie", "BoxSet"]),
    ("Series", &["Series", "Season", "Episode"]),
    ("Trailer", &["Trailer"]),
    ("Book", &["Book", "AudioBook"]),
    ("Music", &["Audio", "MusicAlbum", "MusicArtist", "MusicVideo"]),
];

/// Hides items rated above the user's maximum, and unrated ones of the blocked kinds, as Jellyfin's `SetUser`.
/// An item without rating takes its parent's, up to two levels, as `OfficialRatingForComparison`.
async fn rating_rule(policy: &crate::models::UserPolicy) -> laravel::Result<Option<Condition>> {
    let kinds: Vec<String> = UNRATED_KINDS.iter().filter(|(t, _)| policy.block_unrated_items.iter().any(|b| b.eq_ignore_ascii_case(t))).flat_map(|(_, k)| k.iter().map(|k| k.to_string())).collect();
    if policy.max_parental_rating.is_none() && kinds.is_empty() {
        return Ok(None);
    }
    let country = crate::jellyfin::api::localization::rating_country().await?;
    let ratings: Vec<Option<String>> = Item::query().filter(Item::official_rating.is_not_null()).distinct().pluck(Item::official_rating).await?;
    let scored: Vec<(String, Option<(i32, i32)>)> = ratings.into_iter().flatten().map(|r: String| {
        let score = crate::jellyfin::api::localization::rating_score(&r, &country).map(|s| s.parts());
        (r, score)
    }).collect();
    let mut conds = Vec::new();
    if let Some(max) = policy.max_parental_rating {
        let limit = (max, policy.max_parental_sub_rating.unwrap_or(0));
        let over: Vec<String> = scored.iter().filter(|(_, s)| s.is_some_and(|s| s > limit)).map(|(r, _)| r.clone()).collect();
        conds.push(!rated_as(&over));
    }
    if !kinds.is_empty() {
        let rated: Vec<String> = scored.iter().filter(|(_, s)| s.is_some()).map(|(r, _)| r.clone()).collect();
        conds.push(Item::kind.is_not_in(kinds) | rated_as(&rated));
    }
    Ok(conds.into_iter().reduce(|a, b| a & b))
}

/// Items whose own rating, else their parent's or grandparent's, is one of `ratings`; never NULL, so it negates safely.
fn rated_as(ratings: &[String]) -> Condition {
    let own = || Item::official_rating.is_not_null() & Item::official_rating.ne("") & Item::official_rating.is_in(ratings.to_vec());
    let none = || Item::official_rating.is_null() | Item::official_rating.eq("");
    let rated = Item::query().filter(own()).select_column(Item::id);
    let through = Item::query().filter(none() & Item::parent_id.is_not_null() & Item::parent_id.is_in(Item::query().filter(own()).select_column(Item::id))).select_column(Item::id);
    own() | (none() & Item::parent_id.is_not_null() & (Item::parent_id.is_in(rated) | Item::parent_id.is_in(through)))
}

/// Items carrying one of `tags`, or under a series or up to two parents that does, as Jellyfin's inherited tags.
/// Matched on `clean_tags`, as Jellyfin's `CleanValue`: case, accents and punctuation do not count.
fn inherits_tag(tags: &[String]) -> Option<Condition> {
    let tagged = tags.iter().filter(|t| !t.trim().is_empty()).map(|t| Item::clean_tags.json_contains(Item::search_key(t))).reduce(|a, b| a | b)?;
    let ids = || Item::query().filter(tagged.clone()).select_column(Item::id);
    let grandparents = Item::query().filter(Item::parent_id.is_in(ids())).select_column(Item::id);
    // The null guards keep the negation true for an item without series or parent.
    let parent = Item::parent_id.is_not_null() & (Item::parent_id.is_in(ids()) | Item::parent_id.is_in(grandparents));
    Some(Item::id.is_in(ids()) | (Item::series_id.is_not_null() & Item::series_id.is_in(ids())) | parent)
}

/// Whether libraries, tags or ratings hide part of the items from `user`.
pub(crate) fn restricted(user: &User) -> bool {
    library_rule(user).is_some() || user.policy.as_ref().is_some_and(|p| !p.blocked_tags.is_empty() || !p.allowed_tags.is_empty() || p.max_parental_rating.is_some() || !p.block_unrated_items.is_empty())
}

/// The item at `id` when `user` may see it.
pub(crate) async fn find_visible(id: Uuid, user: &User) -> laravel::Result<Option<Item>> {
    let Some(item) = Item::find(id).await? else { return Ok(None) };
    Ok(may_see(user, &item).await?.then_some(item))
}

/// Whether `visible(user)` keeps `item`; without restrictions only a private playlist needs a query.
pub(crate) async fn may_see(user: &User, item: &Item) -> laravel::Result<bool> {
    if restricted(user) {
        return Item::query().filter(Item::id.eq(item.id) & visible(user).await?).exists().await;
    }
    if item.kind != "Playlist" || item.open_access {
        return Ok(true);
    }
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(item.id) & PlaylistUser::user_id.eq(user.id)).exists().await
}

/// The libraries `user` may open, as Jellyfin's `IsVisible`: `None` for all, else whether the ids are the blocked ones, and the ids.
pub(crate) fn library_rule(user: &User) -> Option<(bool, Vec<Uuid>)> {
    let policy = user.policy.as_ref()?;
    let ids = |folders: &[String]| folders.iter().filter_map(|f| parse_id(f)).collect::<Vec<Uuid>>();
    if !policy.blocked_media_folders.is_empty() {
        Some((true, ids(&policy.blocked_media_folders)))
    } else if policy.enable_all_folders {
        None
    } else {
        Some((false, ids(&policy.enabled_folders)))
    }
}

/// Whether `user` may open an item of `library`; an item outside any library is open to all.
pub(crate) fn library_allowed(user: &User, library: Option<Uuid>) -> bool {
    match (library_rule(user), library) {
        (Some((blocked, ids)), Some(id)) => ids.contains(&id) != blocked,
        _ => true,
    }
}

/// Items with a track of `kind` (`Audio` or `Subtitle`) in one of the comma-separated languages, as Jellyfin's: exact match, `und` for a track without language.
/// An alternate version counts for its primary item, and a folder for what is under it.
// shortcut: loads each item's media per request, a stream table would answer by index when libraries grow.
pub(crate) async fn with_languages(kind: &str, list: &str) -> laravel::Result<Condition> {
    let wanted: Vec<&str> = list.split(',').filter(|l| !l.is_empty()).collect();
    let mut found: HashSet<Uuid> = HashSet::new();
    for item in Item::query().with(Item::media).filter(Item::media_id.is_not_null()).get().await? {
        let hit = item.media_data().into_iter().flat_map(|m| &m.streams).any(|s| s.kind == kind && wanted.iter().any(|w| same_language(w, s.language.as_deref())));
        if hit {
            found.insert(item.primary_version_id.unwrap_or(item.id));
        }
    }
    let mut frontier: Vec<Uuid> = found.iter().copied().collect();
    while !frontier.is_empty() {
        let items = Item::query().filter(Item::id.is_in(&frontier)).get().await?;
        frontier = items.iter().flat_map(|i| [i.parent_id, i.series_id]).flatten().filter(|id| found.insert(*id)).collect();
    }
    Ok(Item::id.is_in(found.into_iter().collect::<Vec<Uuid>>()))
}

/// A track's language is its code, or `und` when it has none.
pub(crate) fn same_language(wanted: &str, track: Option<&str>) -> bool {
    match track.filter(|t| !t.is_empty()) {
        Some(track) => track == wanted,
        None => wanted == "und",
    }
}

/// Items with a `user_item` row of this user matching `cond`.
fn user_item(user: &User, cond: Condition) -> Condition {
    Item::id.is_in(UserItem::query().filter(UserItem::user_id.eq(user.id) & cond).select_column(UserItem::item_id))
}

/// `GET /items`: a filtered, sorted page of items.
/// TrailersController: the items listing restricted to trailers.
pub async fn trailers(user: Authenticated<User>, Query(mut query): Query<ItemQuery>, shape: Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Listing>> {
    query.include_item_types = Some("Trailer".into());
    index(user, Query(query), shape, server).await
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Listing>> {
    // Like Jellyfin, no parent, recursion, ids or filter (`HasFilters` makes the root a search): the user's root folders.
    if query.parent_id.as_deref().and_then(parse_id).is_none() && query.recursive != Some(true) && query.ids.is_none() && !query.has_filters() {
        let mut items = library_views(&server.id, Some(&user)).await?;
        items.push(playlists_folder(&user, &server.id).await?);
        let items: Vec<View> = items.into_iter().map(|v| v.shaped(&shape)).collect();
        let total_record_count = items.len() as u64;
        return Ok(Json(Listing::Roots(Paged { items, total_record_count, start_index: 0 })));
    }
    if let Some(term) = searched(&query) {
        return Ok(Json(Listing::Found(super::search::items(&user, &query, term, &shape, &server.id).await?)));
    }
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let first = query.sort_by.as_deref().and_then(|s| s.split(',').next());
    let descending = query.sort_order.as_deref().and_then(|s| s.split(',').next()) == Some("Descending");
    let column = match first {
        Some("DateCreated") => "created_at",
        Some("PremiereDate") => "premiere_date",
        Some("ProductionYear") => "year",
        Some("CommunityRating") => "community_rating",
        Some("CriticRating") => "critic_rating",
        Some("Runtime") => "runtime_seconds",
        _ => "sort_name",
    };
    let start_index = query.start_index.unwrap_or(0);
    let items = if first == Some("Random") {
        base.order_by(db::random())
    } else {
        let by = |c| if descending { col(c).desc() } else { col(c).asc() };
        let ordered = match first {
            // shortcut: plays recorded on an alternate version are not counted; join the versions if clients mind.
            Some(field @ ("DatePlayed" | "PlayCount")) => {
                let stat = if field == "PlayCount" { col("play_count") } else { col("last_played_at") };
                let played = db::table("user_item").select([stat.max()]).filter(col("user_item.item_id").eq(col("items.id")) & col("user_item.user_id").eq(user.id));
                base.order_by(if descending { played.desc() } else { played.asc() })
            }
            _ => base.order_by(by(column)),
        };
        // Jellyfin's later sort fields take the first order when SortOrder has one; SortName settles ties.
        ordered.order_by(by("sort_name"))
    };
    let mut items = match query.limit {
        Some(limit) => items.offset(start_index).limit(limit),
        None => items.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, query.limit, items.len()).await?;
    let items = listing::resources(&mut items, &user, &server.id, &shape).await?;
    Ok(Json(Listing::Items(Page { items, total_record_count, start_index })))
}

/// `GET /items/{id}`: one item with its genres.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<Json<Detail>> {
    let id = parse_id(&id).or_abort(404)?;
    // Ids are UUIDs, unique across tables: the item is looked up first, the library and person only on a miss.
    let mut item = match Item::query().with(Item::genres).with(Item::people).with(Item::media).find(id).await? {
        Some(item) if may_see(&user, &item).await? => item,
        Some(_) => return Err(laravel::abort(404)),
        None => {
            if let Some((library, path)) = library_of(id).await?.filter(|(l, _)| library_allowed(&user, Some(l.id))) {
                let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await? as i64;
                return Ok(Json(Detail::Library(match path {
                    Some(path) => physical_folder(&library, &path, children, &server.id),
                    None => view(&library, children, &server.id),
                })));
            }
            if id == playlists_id() || id == user.id {
                return Ok(Json(Detail::Library(playlists_folder(&user, &server.id).await?)));
            }
            if let Some(live) = live_tv_view(&user, &server.id).await?.filter(|v| v.id == id.simple().to_string()) {
                return Ok(Json(Detail::Library(live)));
            }
            if let Some(person) = Person::find(id).await? {
                // The client shows a section per kind with a non-zero count.
                let of_kind = |kind: &str| Item::query().filter(Item::kind.eq(kind) & Item::people.exists_where(Person::id.eq(id)));
                let favorite = favorite_names(&user).await?.contains(&person.id.simple().to_string());
                return Ok(Json(Detail::Person(PersonDetail {
                    person: person_with_data(&person, &server.id, favorite),
                    movie_count: of_kind("Movie").count().await?,
                    series_count: of_kind("Series").count().await?,
                    episode_count: of_kind("Episode").count().await?,
                })));
            }
            // A year's id is a hash of its name, so the years are matched one by one.
            let year = super::extras::visible_years(&user).await?.into_iter().find(|y| crate::jellyfin::name_id::name_id("Year", &y.to_string()) == id);
            return Ok(Json(Detail::Year(super::extras::year_resource(year.or_abort(404)?, &server.id))));
        }
    };
    let deletable = super::deletion::can_delete(&user, &item).await?;
    let mut resource = listing::resources_with(std::slice::from_mut(&mut item), &user, &server.id, &Shape::full(), |_| deletable).await?.into_iter().next().or_abort(404)?;
    let media = if let Some(media) = item.media_data() {
        let culture = resources::culture(&request).await?;
        let versions = super::versions::of(&item).await?;
        let mut sources: Vec<resources::MediaSourceResource> = versions.iter().map(|v| resources::dto_media_source(v, &culture)).collect();
        crate::jellyfin::tracks::for_user(&item, &user, &mut sources).await?;
        let own = item.id.simple().to_string();
        resource.media_streams = Some(sources.iter().find(|s| s.id == own).map_or_else(|| resources::media_streams(media, &culture), |s| s.media_streams.clone()));
        Some(MediaDetail { media_source_count: (sources.len() != 1).then_some(sources.len()), media_sources: sources })
    } else {
        None
    };
    Ok(Json(Detail::Item(ItemDetail { item: resource, media })))
}

/// `GET /users/{user_id}/items/{id}`: the user comes from the token, not the path.
pub async fn show_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, server: Section<Server>, request: Request) -> laravel::Result<Json<Detail>> {
    show(user, Params(id), server, request).await
}

/// `GET /items/latest`, as Jellyfin 12.4: the newest videos under the parent, else under the user's first library not
/// excluded from Latest, which picks the rule: a TV library gives one entry per series (`latest_shows`), a movie library
/// the newest versions, no library both. Episodes of one series then show as the series, counted in ChildCount.
pub async fn latest(Authenticated(user): Authenticated<User>, Query(mut query): Query<ItemQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Vec<ItemResource>>> {
    let config = user.configuration.clone().unwrap_or_default();
    if config.hide_played_in_latest {
        query.is_played = query.is_played.or(Some(false));
    }
    query.recursive = Some(true);
    let limit = query.limit.unwrap_or(20) as usize;
    let grouped = query.group_items != Some(false);
    let mut conds = conditions(&user, &query).await?;
    if query.include_item_types.is_none() {
        conds.push(Item::kind.is_in(["Movie", "Episode", "Video", "MusicVideo", "Trailer"]));
    }
    let kind = match query.parent_id.as_deref().and_then(parse_id) {
        Some(id) => Library::find(id).await?.map(|l| l.kind),
        None => {
            let excluded: Vec<Uuid> = config.latest_items_excludes.iter().filter_map(|id| parse_id(id)).collect();
            if !excluded.is_empty() {
                conds.push(Item::library_id.is_null() | Item::library_id.is_not_in(excluded.clone()));
            }
            let libraries = Library::query().order_by(Library::name).get().await?;
            libraries.into_iter().find(|l| library_allowed(&user, Some(l.id)) && !excluded.contains(&l.id)).map(|l| l.kind)
        }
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
            all.sort_by(|a, b| (b.created_at, b.id).cmp(&(a.created_at, a.id)));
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
    let mut series: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&ids)).get().await?.into_iter().map(|i| (i.id, i)).collect();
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
    let mut resources = listing::resources(&mut items, &user, &server.id, &shape).await?;
    for resource in &mut resources {
        if let Some(count) = counts.get(&resource.id) {
            resource.child_count = Some(*count);
        }
    }
    Ok(Json(resources))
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
    picks.sort_by(|a, b| (b.2, b.0).cmp(&(a.2, a.0)));
    Ok(picks.into_iter().filter_map(|p| loaded.remove(&p.0)).take(limit).collect())
}

/// `GET /user_items/resume`: the shows in progress, at their cursor, and the other videos with a saved position, most recent first; like Jellyfin, played ones count too.
pub async fn resume(Authenticated(user): Authenticated<User>, server: Section<Server>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<Json<Page>> {
    // Every playable item here is a video: an audio or book row is empty.
    let videos = query.media_types.as_deref().is_none_or(|types| types.is_empty() || types.split(',').any(|t| t.eq_ignore_ascii_case("Video")));
    if !videos {
        return Ok(Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0 }));
    }
    let types = |list: Option<&str>| -> Vec<String> { list.unwrap_or_default().split(',').filter(|t| !t.is_empty()).map(str::to_owned).collect() };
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
        .filter(col("user_item.user_id").eq(user.id) & col("user_item.position_seconds").gt(0) & col("items.kind").ne("Episode"));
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
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let start = query.start_index.unwrap_or(0) as usize;
    let page: Vec<Uuid> = found.iter().skip(start).take(query.limit.map_or(usize::MAX, |l| l as usize)).map(|f| f.1).collect();
    let total_record_count = if shape.total() { found.len() } else { start + page.len() } as u64;
    let mut by_id: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&page)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let mut items: Vec<Item> = page.iter().filter_map(|id| by_id.remove(id)).collect();
    let items = listing::resources(&mut items, &user, &server.id, &shape).await?;
    Ok(Json(Page { items, total_record_count, start_index: start as u64 }))
}

#[derive(db::FromRow)]
struct LibraryCount {
    library_id: Uuid,
    children: i64,
}
