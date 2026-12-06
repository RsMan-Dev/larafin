use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::Value;

use crate::config::server::Server;
use crate::jellyfin::api::items::{ItemQuery, conditions, find_visible, restricted, searched, visible};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::api::search::Hit;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::{self, UserDataResource, parse_id};
use crate::models::{Genre, Image, Item, Library, NameFavorite, Person, User};

/// Paging and the name search, read from the same query string as `ItemQuery`.
#[laravel::query]
pub struct Paging {
    search_term: Option<String>,
    pub(crate) start_index: Option<u64>,
    pub(crate) limit: Option<u64>,
    name_starts_with: Option<String>,
    name_less_than: Option<String>,
    name_starts_with_or_greater: Option<String>,
    parent_id: Option<String>,
}

/// The credit filters of `/persons`.
#[laravel::query]
pub struct PersonFilter {
    person_types: Option<String>,
    exclude_person_types: Option<String>,
    appears_in_item_id: Option<String>,
    is_favorite: Option<bool>,
    filters: Option<String>,
}

/// Jellyfin's paged list of typed resources: `{Items, TotalRecordCount, StartIndex}`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Paged<T> {
    pub items: Vec<T>,
    pub total_record_count: u64,
    pub start_index: u64,
}

/// A list with no items, shaped like a theme or owner result.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct OwnedPage {
    pub(crate) items: Vec<Item>,
    pub(crate) total_record_count: u64,
    pub(crate) start_index: u64,
    pub(crate) owner_id: String,
}

/// A genre, music genre, artist or studio known by name, or a year, as Jellyfin's name resource.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Named {
    pub(crate) name: String,
    pub(crate) id: String,
    pub(crate) server_id: String,
    #[serde(rename = "Type")]
    pub(crate) kind: &'static str,
    pub(crate) image_tags: HashMap<&'static str, String>,
    pub(crate) backdrop_image_tags: Vec<String>,
    pub(crate) channel_id: Option<String>,
    pub(crate) image_blur_hashes: HashMap<&'static str, HashMap<String, String>>,
    pub(crate) location_type: &'static str,
    pub(crate) media_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) user_data: Option<UserDataResource>,
    #[serde(flatten)]
    pub(crate) counts: NameCounts,
}

impl Named {
    pub(crate) fn new(kind: &'static str, id: String, name: &str, server_id: &str) -> Self {
        Named { name: name.to_owned(), id, server_id: server_id.to_owned(), kind, image_tags: HashMap::new(), backdrop_image_tags: Vec::new(), channel_id: None, image_blur_hashes: HashMap::new(), location_type: "FileSystem", media_type: "Unknown", user_data: None, counts: NameCounts::default() }
    }
}

/// What a response shows of its persons: the server, the user's favorites, and whether it shows their user data and counts.
#[derive(Default)]
pub struct PersonView {
    pub server_id: String,
    pub favorites: HashSet<String>,
    pub user_data: bool,
    pub tally: Option<Tally>,
}

impl PersonView {
    pub fn visible(&self, key: &str) -> bool {
        key != "UserData" || self.user_data
    }
}

#[larafin_macros::serialize_extension(view = PersonView, rename_all = "PascalCase")]
impl Person {
    #[append]
    fn server_id(&self, view: &PersonView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "Person"
    }

    #[append]
    fn backdrop_image_tags(&self) -> Vec<String> {
        Vec::new()
    }

    #[append(null)]
    fn channel_id(&self) -> Option<String> {
        None
    }

    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        self.primary().map(|i| ("Primary", resources::image_tag(i))).into_iter().collect()
    }

    #[append]
    fn image_blur_hashes(&self) -> HashMap<&'static str, HashMap<String, String>> {
        self.primary().and_then(|i| Some((resources::image_tag(i), i.blurhash.clone()?))).map(|(tag, hash)| HashMap::from([("Primary", HashMap::from([(tag, hash)]))])).unwrap_or_default()
    }

    #[append]
    fn location_type(&self) -> &'static str {
        "FileSystem"
    }

    #[append]
    fn media_type(&self) -> &'static str {
        "Unknown"
    }

    #[append(when)]
    fn user_data(&self, view: &PersonView) -> UserDataResource {
        let id = self.id.simple().to_string();
        name_user_data("Person", &self.name, &id, view.favorites.contains(&id))
    }

    #[append(flatten)]
    fn counts(&self, view: &PersonView) -> NameCounts {
        NameCounts::of(view.tally.as_ref(), &self.id.simple().to_string())
    }

    fn primary(&self) -> Option<&Image> {
        self.images.as_ref().and_then(|images| images.iter().find(|i| i.kind == "Primary"))
    }
}

/// The key Jellyfin gives a person, genre or studio: its kind, then its name without diacritics.
pub(crate) fn name_key(kind: &str, name: &str) -> String {
    format!("{kind}-{}", Item::remove_diacritics(name))
}

/// The placeholder user data of a studio or person, keyed as Jellyfin keys them.
pub(crate) fn name_user_data(kind: &str, name: &str, id: &str, is_favorite: bool) -> UserDataResource {
    UserDataResource { playback_position_ticks: 0, played_percentage: None, play_count: 0, is_favorite, likes: None, played: false, last_played_date: None, key: name_key(kind, name), item_id: parse_id(id).unwrap_or_default(), unplayed_item_count: None }
}

/// The `name_id`s of the persons, genres and studios the user marked as favorite.
pub(crate) async fn favorite_names(user: &User) -> laravel::Result<HashSet<String>> {
    Ok(NameFavorite::query().filter(NameFavorite::user_id.eq(user.id)).pluck(NameFavorite::name_id).await?.into_iter().collect())
}

/// The favorite ids as the `id` columns of the names hold them.
fn favorite_uuids(favorites: &HashSet<String>) -> Vec<Uuid> {
    favorites.iter().filter_map(|id| parse_id(id)).collect()
}

/// Holds for a genre of at least one of the `matching` items. EXISTS stops at each genre's first video (0.05 ms for movies,
/// where IN walks them all, 0.7 ms); tracks and albums are rarer, so IN walks only them (2.4 to 0.02 ms without music).
pub(crate) fn tagging(matching: db::Builder<Item>, query: &ItemQuery) -> db::Condition {
    let music = query.include_item_types.as_deref().is_some_and(|kinds| kinds.split(',').all(|k| k.trim().eq_ignore_ascii_case("Audio") || k.trim().eq_ignore_ascii_case("MusicAlbum")));
    if music {
        return Genre::id.is_in(db::table("genre_item").select(["genre_id"]).filter(col("item_id").is_in(matching.select_column(Item::id))));
    }
    let items = matching.filter(col("items.id").eq(col("genre_item.item_id")));
    db::exists(db::table("genre_item").filter(col("genre_item.genre_id").eq(col("genres.id"))).filter(db::exists(items)))
}

/// Item counts by element Id, then by kind: genres, studios and persons.
pub(crate) type Tally = HashMap<String, HashMap<String, u64>>;

/// Jellyfin's `ItemCounts` of a genre, studio or person; every field is absent unless asked for.
#[derive(Serialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct NameCounts {
    #[serde(skip_serializing_if = "Option::is_none")]
    child_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    movie_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trailer_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    song_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artist_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    music_video_count: Option<u64>,
}

impl NameCounts {
    /// The counts of `id`, or none when the request did not ask (`tally` is `None`).
    pub(crate) fn of(tally: Option<&Tally>, id: &str) -> Self {
        let Some(tally) = tally else { return Self::default() };
        let kinds = tally.get(id);
        let n = |kind: &str| Some(kinds.and_then(|k| k.get(kind)).copied().unwrap_or(0));
        let (program, series, episode, movie, trailer, album, song, artist, video) = (n("LiveTvProgram"), n("Series"), n("Episode"), n("Movie"), n("Trailer"), n("MusicAlbum"), n("Audio"), n("MusicArtist"), n("MusicVideo"));
        let child_count = [program, series, episode, movie, trailer, album, song, artist, video].iter().flatten().sum();
        Self { child_count: Some(child_count), program_count: program, series_count: series, episode_count: episode, movie_count: movie, trailer_count: trailer, album_count: album, song_count: song, artist_count: artist, music_video_count: video }
    }
}

/// Genres and studios are counted when the request lists item types or asks for `ItemCounts`.
fn counts_asked(query: &ItemQuery, shape: &Shape) -> bool {
    query.include_item_types.as_deref().is_some_and(|t| !t.is_empty()) || shape.has("ItemCounts")
}

/// The request's filters without its kind filter, so the counts cover every kind.
// shortcut: other ItemQuery filters also narrow the counts, Jellyfin keeps only parent, media type, exclusions and played; narrow the clone if a client shows wrong counts.
async fn scoped(user: &User, query: &ItemQuery) -> laravel::Result<Vec<db::Condition>> {
    let mut clone = query.clone();
    clone.include_item_types = None;
    conditions(user, &clone).await
}

/// Visible episodes per series under the request's filters: what a series lends its genres and studios to.
async fn episodes_per_series(conds: Vec<db::Condition>) -> laravel::Result<HashMap<Uuid, u64>> {
    let rows = conds.into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(col("kind").eq("Episode") & !col("series_id").is_null())
        .group_by(["series_id"]).select(("series_id", col("*").count().alias("total")))
        .get::<(Uuid, i64)>().await?;
    Ok(rows.into_iter().map(|(s, n)| (s, n as u64)).collect())
}

/// Genre counts of `ids`: their direct items, then the episodes of a series that carries the genre but not the episode.
pub(crate) async fn genre_counts(user: &User, query: &ItemQuery, ids: &[Uuid]) -> laravel::Result<Tally> {
    let conds = scoped(user, query).await?;
    let direct = conds.clone().into_iter().fold(db::table("genre_item").join("items", col("items.id").eq(col("genre_item.item_id"))), |q, c| q.filter(c));
    let direct = direct.filter(col("genre_item.genre_id").is_in(ids)).group_by(["genre_item.genre_id", "items.kind", "items.series_id"]).select(("genre_item.genre_id", "items.kind", "items.series_id", col("*").count().alias("total"))).get::<(Uuid, String, Option<Uuid>, i64)>().await?;
    // Summed here rather than joined: SQLite otherwise walks every episode once per genre.
    let series: Vec<(Uuid, Uuid)> = db::table("genre_item").join("items", col("items.id").eq(col("genre_item.item_id")))
        .filter(col("items.kind").eq("Series") & col("genre_item.genre_id").is_in(ids))
        .select(["genre_item.genre_id", "genre_item.item_id"]).get().await?;
    let episodes = episodes_per_series(conds).await?;
    let mut tally = Tally::new();
    let mut own: HashMap<(Uuid, Uuid), u64> = HashMap::new();
    for (genre, kind, series_id, total) in direct {
        if let (true, Some(s)) = (kind == "Episode", series_id) {
            *own.entry((genre, s)).or_default() += total as u64;
        }
        *tally.entry(genre.simple().to_string()).or_default().entry(kind).or_default() += total as u64;
    }
    for (genre, s) in series {
        let inherited = episodes.get(&s).copied().unwrap_or(0).saturating_sub(own.get(&(genre, s)).copied().unwrap_or(0));
        if inherited > 0 {
            *tally.entry(genre.simple().to_string()).or_default().entry("Episode".to_owned()).or_default() += inherited;
        }
    }
    Ok(tally)
}

/// Studio counts of `names`: the items that carry the name, and the episodes whose series carries it.
pub(crate) async fn studio_counts(user: &User, query: &ItemQuery, names: &[String]) -> laravel::Result<Tally> {
    let conds = scoped(user, query).await?;
    let rows = conds.clone().into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(!col("studios").is_null())
        .select(["id", "kind", "series_id", "studios"])
        .get::<(Uuid, String, Option<Uuid>, db::Json<Vec<String>>)>().await?;
    let wanted: HashSet<&String> = names.iter().collect();
    let own = |studios: &db::Json<Vec<String>>| studios.0.iter().filter(|n| wanted.contains(n)).cloned().collect::<BTreeSet<String>>();
    let series: HashMap<Uuid, BTreeSet<String>> = rows.iter().filter(|r| r.1 == "Series").map(|r| (r.0, own(&r.3))).collect();
    let mut tally = Tally::new();
    let mut add = |name: &str, kind: &str, n: u64| *tally.entry(resources::studio_id(name)).or_default().entry(kind.to_owned()).or_default() += n;
    for (_, kind, series_id, studios) in &rows {
        let inherited = series_id.filter(|_| kind == "Episode").and_then(|s| series.get(&s));
        // An episode that repeats its series' studio is already among the series' episodes below.
        for name in own(studios).into_iter().filter(|n| !inherited.is_some_and(|i| i.contains(n))) {
            add(&name, kind, 1);
        }
    }
    for (s, total) in episodes_per_series(conds).await? {
        for name in series.get(&s).into_iter().flatten() {
            add(name, "Episode", total);
        }
    }
    Ok(tally)
}

/// Person counts of `ids`: the visible items they are credited on, episodes only by their own credit.
pub(crate) async fn person_counts(user: &User, ids: &[Uuid]) -> laravel::Result<Tally> {
    let conds = vec![Item::primary_version_id.is_null(), visible(user).await?];
    let rows = conds.into_iter().fold(db::table("item_person").join("items", col("items.id").eq(col("item_person.item_id"))), |q, c| q.filter(c))
        .filter(col("item_person.person_id").is_in(ids))
        .distinct()
        .select(["item_person.person_id", "items.id", "items.kind"])
        .get::<(Uuid, Uuid, String)>().await?;
    let mut tally = Tally::new();
    for (person, _, kind) in rows {
        *tally.entry(person.simple().to_string()).or_default().entry(kind).or_default() += 1;
    }
    Ok(tally)
}

/// Jellyfin's full JSON of a genre, studio, year or artist known only by name: placeholders around the resource.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameDetail<T> {
    #[serde(flatten)]
    resource: T,
    etag: String,
    date_created: String,
    can_delete: bool,
    can_download: bool,
    sort_name: String,
    chapters: Vec<String>,
    external_urls: Vec<String>,
    enable_media_source_display: bool,
    provider_ids: HashMap<String, String>,
    parent_id: Option<String>,
    people: Vec<String>,
    studios: Vec<String>,
    genre_items: Vec<String>,
    genres: Vec<String>,
    remote_trailers: Vec<String>,
    taglines: Vec<String>,
    tags: Vec<String>,
    locked_fields: Vec<String>,
    local_trailer_count: u32,
    special_feature_count: u32,
    play_access: &'static str,
    lock_data: bool,
}

/// `resource` as Jellyfin's `CreateItemByName` item named `name`, which exists for any name once asked for.
pub(crate) async fn name_detail<T>(resource: T, name: &str) -> laravel::Result<NameDetail<T>> {
    // Jellyfin dates a name by its metadata folder, made during the first scan: the oldest item here.
    let first: Option<laravel::time::Timestamp> = db::table("items").min("created_at").await?;
    let date_created = first.map_or_else(|| resources::NEVER.to_owned(), |d| d.to_string());
    Ok(NameDetail { resource, etag: crate::jellyfin::name_id::etag(&format!("{name}{date_created}")), date_created, can_delete: false, can_download: false,
        sort_name: Item::sort_key(name), chapters: Vec::new(), external_urls: Vec::new(), enable_media_source_display: true, provider_ids: HashMap::new(), parent_id: None,
        people: Vec::new(), studios: Vec::new(), genre_items: Vec::new(), genres: Vec::new(), remote_trailers: Vec::new(), taglines: Vec::new(), tags: Vec::new(),
        locked_fields: Vec::new(), local_trailer_count: 0, special_feature_count: 0, play_access: "Full", lock_data: false })
}

/// `GET /genres`: genres with at least one item matching the filters, by name.
pub async fn genres(auth: Authenticated<User>, query: Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Paged<Named>>> {
    let counted = counts_asked(&query, &shape);
    genres_of(auth, query, page, shape, server, counted).await
}

async fn genres_of(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, server: Section<Server>, counted_asked: bool) -> laravel::Result<Json<Paged<Named>>> {
    let (favorite, query) = query.take_favorite();
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let mut base = Genre::query().filter(tagging(matching, &query));
    if let Some(favorite) = favorite {
        let ids = favorite_uuids(&favorite_names(&user).await?);
        base = base.filter(if favorite { Genre::id.is_in(ids) } else { Genre::id.is_not_in(ids) });
    }
    let counted = base.clone();
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(Genre::name).offset(start_index);
    let genres = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, page.limit, genres.len()).await?;
    let ids: Vec<Uuid> = genres.iter().map(|g| g.id).collect();
    let tally = if counted_asked { Some(genre_counts(&user, &query, &ids).await?) } else { None };
    let items = genres.iter().map(|g| {
        let id = g.id.simple().to_string();
        Named { counts: NameCounts::of(tally.as_ref(), &id), ..Named::new("Genre", id, &g.name, &server.id) }
    }).collect();
    Ok(Json(Paged { items, total_record_count, start_index }))
}

/// `GET /genres/{name}`: one genre with its counts; an unknown name is a genre without items, as Jellyfin makes one.
pub async fn genre(auth: Authenticated<User>, name: Params<String>, query: Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<NameDetail<Named>>> {
    genre_of("Genre", auth, name, query, server).await
}

/// A genre answering as `kind` ("Genre" or "MusicGenre"), keyed `kind-name` like Jellyfin keys it.
async fn genre_of(kind: &'static str, Authenticated(user): Authenticated<User>, Params(name): Params<String>, Query(query): Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<NameDetail<Named>>> {
    let id = Genre::query().filter(Genre::name.eq(&name)).first().await?.map_or_else(|| crate::jellyfin::name_id::name_id("Genre", &name), |g| g.id);
    let tally = genre_counts(&user, &query, &[id]).await?;
    let id_text = id.simple().to_string();
    let favorite = favorite_names(&user).await?.contains(&id_text);
    let resource = Named { kind, user_data: Some(name_user_data(kind, &name, &id_text, favorite)), counts: NameCounts::of(Some(&tally), &id_text), ..Named::new(kind, id_text, &name, &server.id) };
    Ok(Json(name_detail(resource, &name).await?))
}

/// `GET /music_genres`: the genres of at least one track or album, as `MusicGenre`.
pub async fn music_genres(auth: Authenticated<User>, Query(mut query): Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Paged<Named>>> {
    // Jellyfin counts a music genre's items only when asked: the kinds forced here are not a request for counts.
    let counted = shape.has("ItemCounts");
    query.include_item_types = Some("Audio,MusicAlbum".to_owned());
    let Json(mut paged) = genres_of(auth, Query(query), page, shape, server, counted).await?;
    paged.items.iter_mut().for_each(|g| g.kind = "MusicGenre");
    Ok(Json(paged))
}

/// `GET /music_genres/{name}`: one genre as `MusicGenre`.
pub async fn music_genre(auth: Authenticated<User>, name: Params<String>, query: Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<NameDetail<Named>>> {
    genre_of("MusicGenre", auth, name, query, server).await
}

/// `GET /artists`: the music artists by name.
pub async fn artists(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Response> {
    artist_page(&user, query, page, shape, &server.id, false).await
}

/// `GET /artists/album_artists`: the music artists that have an album.
pub async fn album_artists(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Response> {
    artist_page(&user, query, page, shape, &server.id, true).await
}

async fn artist_page(user: &User, query: ItemQuery, page: Paging, shape: Shape, server_id: &str, with_album: bool) -> laravel::Result<Response> {
    let mut conds = conditions(user, &query).await?;
    conds.push(Item::kind.eq("MusicArtist"));
    if with_album {
        // An album hangs under its artist.
        conds.push(Item::id.is_in(Item::query().filter(Item::kind.eq("MusicAlbum")).select_column(Item::parent_id)));
    } else {
        // Jellyfin's artists are those of the tracks; an album's `Various Artists` is no artist of its own.
        // No `distinct()`: a JSON column has no equality in Postgres, so the names are deduplicated here.
        let names: HashSet<String> = Item::query().filter(Item::kind.eq("Audio")).pluck(Item::artists).await?.into_iter().flatten().flat_map(|j| j.0).collect();
        conds.push(Item::name.is_in(names.into_iter().collect::<Vec<String>>()));
    }
    let base = conds.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(Item::sort_name).offset(start_index);
    let mut artists = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, page.limit, artists.len()).await?;
    let mut view = listing::view(&mut artists, user, server_id, shape).await?;
    // One pass over the tracks: each artist of a track gets its run time, as Jellyfin sums it.
    let of_page = artists.iter().map(|a| Item::artists.json_contains(a.name.as_str())).reduce(|a, b| a | b);
    let tracks: Vec<(Option<db::Json<Vec<String>>>, Option<i64>)> = match of_page {
        Some(of_page) => Item::query().filter(Item::kind.eq("Audio") & of_page).get().await?.into_iter().map(|t| (t.artists, t.duration_ticks)).collect(),
        None => Vec::new(),
    };
    let mut run_ticks: HashMap<String, i64> = HashMap::new();
    for (names, ticks) in tracks {
        for name in names.into_iter().flat_map(|j| j.0) {
            *run_ticks.entry(name).or_default() += ticks.unwrap_or(0);
        }
    }
    view.artist_run_ticks = artists.iter().filter_map(|a| run_ticks.get(&a.name).map(|t| (a.id, *t))).collect();
    Ok(view.scope(|| Json(Page { items: artists, total_record_count, start_index }).into_response()))
}

/// `GET /artists/{name}`: one music artist; an unknown name is an artist without items, as Jellyfin makes one.
pub async fn artist(Authenticated(user): Authenticated<User>, Params(name): Params<String>, server: Section<Server>) -> laravel::Result<Response> {
    let Some(mut item) = Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.eq(&name)).first().await? else {
        let id = crate::jellyfin::name_id::name_id("MusicArtist", &name);
        let resource = Named { user_data: Some(name_user_data("Artist", &name, &id.simple().to_string(), false)), counts: NameCounts::of(Some(&Tally::new()), ""), ..Named::new("MusicArtist", id.simple().to_string(), &name, &server.id) };
        return Ok(Json(name_detail(resource, &name).await?).into_response());
    };
    // Jellyfin counts the tracks the artist sings or heads, and the albums it heads.
    let heads = Item::album_artist_list.json_contains(name.as_str()) | (Item::album_artist_list.is_null() & Item::artists.json_contains(name.as_str()));
    let headed: Vec<Uuid> = Item::query().filter(Item::kind.eq("MusicAlbum") & heads).pluck(Item::id).await?;
    let albums = headed.len() as u64;
    // A track's album artists are its album's.
    let songs = Item::query().filter(Item::kind.eq("Audio") & (Item::artists.json_contains(name.as_str()) | Item::parent_id.is_in(headed))).count().await?;
    let mut view = listing::view(std::slice::from_mut(&mut item), &user, &server.id, Shape::full()).await?;
    view.artist_counts.insert(item.id, (songs, albums));
    Ok(view.scope(|| Json(item).into_response()))
}

/// `GET /persons`: every person, by name, with a primary image tag when one is stored.
pub async fn persons(Authenticated(user): Authenticated<User>, Query(page): Query<Paging>, Query(filter): Query<PersonFilter>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Response> {
    let favorites = favorite_names(&user).await?;
    let mut base = Person::query();
    let credited = |c: db::Condition| Person::id.is_in(db::table("item_person").select(["person_id"]).filter(c));
    let list = |s: &Option<String>| s.as_deref().unwrap_or_default().split(',').filter(|t| !t.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let (types, excluded) = (list(&filter.person_types), list(&filter.exclude_person_types));
    if !types.is_empty() {
        base = base.filter(credited(col("kind").is_in(types)));
    }
    if !excluded.is_empty() {
        base = base.filter(credited(col("kind").is_not_in(excluded)));
    }
    if let Some(item) = filter.appears_in_item_id.as_deref().and_then(parse_id) {
        base = base.filter(credited(col("item_id").eq(item)));
    }
    let favorite = filter.is_favorite.or(filter.filters.as_deref().unwrap_or_default().split(',').any(|f| f == "IsFavorite").then_some(true));
    if let Some(favorite) = favorite {
        let ids = favorite_uuids(&favorites);
        base = base.filter(if favorite { Person::id.is_in(ids) } else { Person::id.is_not_in(ids) });
    }
    if restricted(&user) {
        base = base.filter(credited(col("item_id").is_in(Item::query().filter(visible(&user).await?).select_column(Item::id))));
    }
    if let Some(term) = page.search_term.as_deref() {
        base = base.filter(Person::search_name.contains(Item::search_key(term)));
    }
    if let Some(prefix) = page.name_starts_with.as_deref().filter(|p| !p.is_empty()) {
        base = base.filter(Person::name.starts_with(prefix));
    }
    if let Some(bound) = page.name_less_than.as_deref().filter(|n| !n.is_empty()) {
        base = base.filter(Person::sort_name.lt(bound.to_lowercase()));
    }
    if let Some(bound) = page.name_starts_with_or_greater.as_deref().filter(|n| !n.is_empty()) {
        base = base.filter(Person::sort_name.ge(bound.to_lowercase()));
    }
    // Items nest library > series > season > episode and an episode carries its series: these reach every descendant.
    if let Some(parent) = page.parent_id.as_deref().and_then(parse_id) {
        let under = Item::query().filter(Item::parent_id.eq(parent) | Item::series_id.eq(parent) | Item::library_id.eq(parent)).select_column(Item::id);
        base = base.filter(Person::id.is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").is_in(under))));
    }
    let counted = base.clone();
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(Person::sort_name).order_by(Person::id).offset(start_index);
    let people = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = listing::total_for(&shape, &counted, start_index, page.limit, people.len()).await?;
    let ids: Vec<Uuid> = people.iter().map(|p| p.id).collect();
    let tally = if shape.has("ItemCounts") { Some(person_counts(&user, &ids).await?) } else { None };
    let view = PersonView { server_id: server.id.clone(), favorites, user_data: shape.user_data(), tally };
    Ok(view.scope(|| Json(Paged { items: people, total_record_count, start_index }).into_response()))
}

/// `GET /persons/{name}`: one person, or 404.
pub async fn person(Authenticated(user): Authenticated<User>, Params(name): Params<String>, server: Section<Server>) -> laravel::Result<Response> {
    let person = Person::query().filter(Person::name.eq(name)).first_or_fail().await?;
    let view = PersonView { server_id: server.id.clone(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
    Ok(view.scope(|| Json(person).into_response()))
}

/// `GET /items/{id}/similar`: as Jellyfin 12.4's local providers. A movie or trailer ranks items by shared genres,
/// tags, studios, directors and actors; a series, album, artist or track takes random items of its kind that share
/// a genre or a tag; anything else has none.
pub async fn similar(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(page): Query<Paging>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Response> {
    let id = parse_id(&id).or_abort(404)?;
    let item = find_visible(id, &user).await?.or_abort(404)?;
    let limit = page.limit.unwrap_or(50) as usize;
    let mut found = match item.kind.as_str() {
        "Movie" | "Trailer" => ranked(&item, &user, limit).await?,
        "Series" | "MusicAlbum" | "MusicArtist" | "Audio" => {
            let own: Vec<Uuid> = db::table("genre_item").filter(col("item_id").eq(id)).pluck("genre_id").await?;
            let tags = item.tags.as_ref().map(|t| t.0.clone()).unwrap_or_default();
            let mut shared = (!own.is_empty()).then(|| Item::id.is_in(db::table("genre_item").select(["item_id"]).filter(col("genre_id").is_in(own))));
            for tag in &tags {
                let has = Item::tags.json_contains(tag.as_str());
                shared = Some(match shared { Some(c) => c | has, None => has });
            }
            let Some(shared) = shared else { return Ok(Json(Page { items: Vec::<Item>::new(), total_record_count: 0, start_index: 0 }).into_response()) };
            let mut query = Item::query().filter(Item::kind.eq(item.kind.as_str()) & Item::id.ne(id) & Item::primary_version_id.is_null() & shared);
            if restricted(&user) {
                query = query.filter(visible(&user).await?);
            }
            query.order_by(db::random()).limit(limit as u64).get().await?
        }
        _ => Vec::new(),
    };
    found.truncate(limit);
    let total_record_count = found.len() as u64;
    let view = listing::view(&mut found, &user, &server.id, shape).await?;
    Ok(view.scope(|| Json(Page { items: found, total_record_count, start_index: 0 }).into_response()))
}

/// MovieSimilarItemsProvider: weights per shared value, the best `3 × limit` kept before the kind and access filters.
pub(crate) async fn ranked(item: &Item, user: &User, limit: usize) -> laravel::Result<Vec<Item>> {
    let mut scores: HashMap<Uuid, i32> = HashMap::new();
    let mut add = |ids: Vec<Uuid>, weight: i32| ids.into_iter().for_each(|i| *scores.entry(i).or_default() += weight);
    // Jellyfin ranks only the wanted kinds: episodes sharing an actor would crowd the movies out.
    let kinds = || Item::kind.is_in(["Movie", "Trailer", "LiveTvProgram"]) & Item::primary_version_id.is_null();
    let pool = || Item::query().filter(kinds()).select_column(Item::id);
    let genres: Vec<Uuid> = db::table("genre_item").filter(col("item_id").eq(item.id)).pluck("genre_id").await?;
    if !genres.is_empty() {
        add(db::table("genre_item").filter(col("genre_id").is_in(genres) & col("item_id").is_in(pool())).pluck("item_id").await?, 10);
    }
    // One query per column: the items sharing any value, then 5 per value they share.
    for (values, column, name) in [(&item.tags, Item::tags, "tags"), (&item.studios, Item::studios, "studios")] {
        let values = values.as_ref().map(|v| v.0.as_slice()).unwrap_or_default();
        let Some(any) = values.iter().map(|v| column.json_contains(v.as_str())).reduce(|a, b| a | b) else { continue };
        let rows: Vec<(Uuid, Option<db::Json<Vec<String>>>)> = db::table("items").filter(kinds() & any).select(["id", name]).get().await?;
        for (id, theirs) in rows {
            let shared = theirs.map_or(0, |t| t.0.iter().filter(|v| values.contains(v)).count() as i32);
            add(vec![id], 5 * shared);
        }
    }
    for (kinds, weight) in [(&["Director"][..], 50), (&["Actor", "GuestStar"][..], 15)] {
        let people: Vec<Uuid> = db::table("item_person").filter(col("item_id").eq(item.id) & col("kind").is_in(kinds.to_vec())).pluck("person_id").await?;
        if !people.is_empty() {
            add(db::table("item_person").filter(col("person_id").is_in(people) & col("item_id").is_in(pool())).pluck("item_id").await?, weight);
        }
    }
    scores.remove(&item.id);
    let mut best: Vec<(Uuid, i32)> = scores.into_iter().collect();
    best.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    best.truncate(limit * 3);
    let rank: HashMap<Uuid, usize> = best.iter().enumerate().map(|(n, (i, _))| (*i, n)).collect();
    let mut query = Item::query().filter(Item::id.is_in(best.into_iter().map(|(i, _)| i).collect::<Vec<_>>()) & kinds());
    if restricted(user) {
        query = query.filter(visible(user).await?);
    }
    let mut items = query.get().await?;
    items.sort_by_key(|i| rank[&i.id]);
    Ok(items)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SearchHint {
    item_id: String,
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    production_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_index_number: Option<i32>,
    media_type: &'static str,
    // Jellyfin sets it only for folders.
    #[serde(skip_serializing_if = "Option::is_none")]
    is_folder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumb_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    backdrop_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_time_ticks: Option<i64>,
    artists: Vec<String>,
    channel_id: Option<String>,
}

impl SearchHint {
    /// A genre, person or studio: only its name and type.
    fn named(id: String, name: &str, kind: &str, primary_image_tag: Option<String>) -> Self {
        Self {
            item_id: id.clone(),
            id,
            name: name.to_owned(),
            kind: kind.to_owned(),
            production_year: None,
            index_number: None,
            parent_index_number: None,
            media_type: "Unknown",
            is_folder: None,
            primary_image_tag,
            thumb_image_tag: None,
            backdrop_image_tag: None,
            series: None,
            run_time_ticks: None,
            artists: Vec::new(),
            channel_id: None,
        }
    }

    fn of(item: &Item, series: Option<String>) -> Self {
        let tag = |kind| resources::image(item, kind, 0).map(resources::image_tag);
        let mut hint = Self::named(item.id.simple().to_string(), &item.name, &item.kind, tag("Primary"));
        hint.production_year = item.year;
        hint.index_number = item.index_number;
        hint.parent_index_number = item.parent_index_number;
        hint.media_type = match item.kind.as_str() {
            "Audio" => "Audio",
            "Movie" | "Episode" | "Video" | "Trailer" => "Video",
            _ => "Unknown",
        };
        hint.is_folder = (!matches!(item.kind.as_str(), "Movie" | "Episode" | "Audio" | "Video" | "Trailer" | "Photo" | "Book")).then_some(true);
        hint.thumb_image_tag = tag("Thumb");
        hint.artists = item.artists.as_ref().map(|a| a.0.clone()).unwrap_or_default();
        hint.backdrop_image_tag = tag("Backdrop");
        hint.series = series;
        hint.run_time_ticks = resources::run_time_ticks(&item);
        hint
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SearchHints {
    search_hints: Vec<SearchHint>,
    total_record_count: u64,
}

/// `GET /search/hints`: the items, people, genres and studios matching the term, best match first; like Jellyfin, a missing term is a 400.
pub async fn hints(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>) -> laravel::Result<Json<SearchHints>> {
    let term = searched(&query).or_abort(400)?;
    let limit = page.limit.unwrap_or(20);
    let mut found = crate::jellyfin::api::search::candidates(&user, &query, term, limit).await?;
    // Jellyfin keeps its item query's order, by sort name, within a score.
    found.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.sort.cmp(&b.sort)));
    let series_ids: Vec<Uuid> = found.iter().filter_map(|c| match &c.hit { Hit::Item(i) => i.series_id, _ => None }).collect();
    let series: HashMap<Uuid, String> = if series_ids.is_empty() { HashMap::new() } else { db::table("items").select(["id", "name"]).filter(col("id").is_in(&series_ids)).get::<(Uuid, String)>().await?.into_iter().collect() };
    let hints: Vec<SearchHint> = found.into_iter().map(|c| match c.hit {
        Hit::Item(i) => SearchHint::of(&i, i.series_id.and_then(|id| series.get(&id).cloned())),
        Hit::Person(p) => SearchHint::named(p.id.simple().to_string(), &p.name, "Person", p.images.as_ref().and_then(|images| images.iter().find(|i| i.kind == "Primary")).map(resources::image_tag)),
        Hit::Genre(id, name) => SearchHint::named(id.simple().to_string(), &name, "Genre", None),
        Hit::Studio(name) => SearchHint::named(resources::studio_id(&name), &name, "Studio", None),
    }).collect();
    let found = hints.len() as u64;
    let search_hints = hints;
    Ok(Json(SearchHints { search_hints, total_record_count: found }))
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Filters {
    genres: Vec<String>,
    tags: Vec<String>,
    official_ratings: Vec<String>,
    years: Vec<i32>,
}

/// `GET /items/filters`: the genres, official ratings and years of the items under a parent.
pub async fn filters(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Filters>> {
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let genres: Vec<String> = Genre::query().filter(tagging(matching.clone(), &query)).order_by(Genre::name).pluck(Genre::name).await?;
    let ratings: Vec<String> = matching.clone().filter(!Item::official_rating.is_null() & !Item::official_rating.eq("")).distinct().order_by(Item::official_rating).pluck(Item::official_rating).await?.into_iter().flatten().collect();
    let tag_lists: Vec<Option<db::Json<Vec<String>>>> = matching.clone().filter(!Item::tags.is_null()).pluck(Item::tags).await?;
    let years: Vec<i32> = matching.filter(!Item::year.is_null()).distinct().order_by(Item::year).pluck(Item::year).await?.into_iter().flatten().filter(|y| *y > 0).collect();
    Ok(Json(Filters { genres, tags: distinct_tags(&tag_lists), official_ratings: ratings, years }))
}

/// Jellyfin groups tags by clean value and shows the smallest spelling of each, sorted.
pub(crate) fn distinct_tags(lists: &[Option<db::Json<Vec<String>>>]) -> Vec<String> {
    let mut tags = std::collections::BTreeMap::<String, String>::new();
    for tag in lists.iter().flatten().flat_map(|list| list.iter()) {
        tags.entry(Item::search_key(tag)).and_modify(|t| if tag < t { tag.clone_into(t) }).or_insert_with(|| tag.clone());
    }
    let mut tags: Vec<String> = tags.into_values().collect();
    tags.sort_unstable();
    tags
}

/// Distinct studio names of the items matching `query`, sorted.
pub(crate) async fn studio_names(conds: Vec<db::Condition>) -> laravel::Result<std::collections::BTreeSet<String>> {
    let lists: Vec<Option<db::Json<Vec<String>>>> = conds.into_iter().fold(Item::query(), |q, c| q.filter(c)).filter(!Item::studios.is_null()).pluck(Item::studios).await?;
    Ok(lists.iter().flatten().flat_map(|names| names.iter()).cloned().collect())
}

/// Every studio name, for search hints and `StudioIds`: reading them costs a scan of the items on each request.
// shortcut: a studio added by a scan shows up to a minute late, forget the key on scan if that matters.
pub(crate) async fn all_studio_names() -> laravel::Result<std::collections::BTreeSet<String>> {
    laravel::cache::store("memory")?.remember("jellyfin.studio_names", 1.minutes(), || studio_names(Vec::new())).await
}

/// Every genre by id and name, for search hints: Genre has no search key column, so the match runs here.
// shortcut: a genre added by a scan shows up to a minute late, as studios do.
pub(crate) async fn all_genres() -> laravel::Result<Vec<(Uuid, String)>> {
    laravel::cache::store("memory")?.remember("jellyfin.genres", 1.minutes(), || async { Ok(Genre::query().get().await?.into_iter().map(|g| (g.id, g.name)).collect()) }).await
}

/// `GET /studios`: studios of the items matching the filters, by name.
pub async fn studios(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Paged<Named>>> {
    let (favorite, query) = query.take_favorite();
    let matching = conditions(&user, &query).await?;
    let favorites = favorite_names(&user).await?;
    let term = page.search_term.as_deref().map(str::to_lowercase);
    let names: Vec<String> = studio_names(matching).await?.into_iter().filter(|n| term.as_ref().is_none_or(|t| n.to_lowercase().contains(t)))
        .filter(|n| favorite.is_none_or(|f| favorites.contains(&resources::studio_id(n)) == f)).collect();
    let start_index = page.start_index.unwrap_or(0);
    let window: Vec<String> = names.iter().skip(start_index as usize).take(page.limit.unwrap_or(u64::MAX) as usize).cloned().collect();
    let tally = if counts_asked(&query, &shape) { Some(studio_counts(&user, &query, &window).await?) } else { None };
    let items = window.iter().map(|n| {
        let id = resources::studio_id(n);
        Named { counts: NameCounts::of(tally.as_ref(), &id), user_data: shape.user_data().then(|| name_user_data("Studio", n, &id, favorites.contains(&id))), ..Named::new("Studio", id, n, &server.id) }
    }).collect();
    Ok(Json(Paged { items, total_record_count: names.len() as u64, start_index }))
}

/// `GET /studios/{name}`: one studio with its counts; an unknown name is a studio without items, as Jellyfin makes one.
pub async fn studio(Authenticated(user): Authenticated<User>, Params(name): Params<String>, Query(query): Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<NameDetail<Named>>> {
    let resource = Named::new("Studio", resources::studio_id(&name), &name, &server.id);
    let favorite = favorite_names(&user).await?.contains(&resource.id);
    let tally = studio_counts(&user, &query, std::slice::from_ref(&name)).await?;
    let resource = Named { counts: NameCounts::of(Some(&tally), &resource.id), user_data: Some(name_user_data("Studio", &name, &resource.id, favorite)), ..resource };
    Ok(Json(name_detail(resource, &name).await?))
}

#[derive(Serialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct Counts {
    artist_count: u64,
    program_count: u64,
    trailer_count: u64,
    song_count: u64,
    album_count: u64,
    music_video_count: u64,
    book_count: u64,
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
    box_set_count: u64,
    item_count: u64,
}

/// `GET /items/counts`: the items the user sees (with `isFavorite`, only their favorites or the others), by type.
pub async fn counts(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Counts>> {
    // The grouped count: the model query has no group_by or aggregate select.
    let rows = conditions(&user, &query).await?.into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .select(("kind", col("*").count().alias("total")))
        .group_by(["kind"])
        .get::<KindCount>()
        .await?;
    let libraries = if query.take_favorite().0 == Some(true) { 0 } else { Library::query().get().await?.iter().filter(|l| super::items::library_allowed(&user, Some(l.id))).count() as u64 };
    let of = |kind: &str| rows.iter().find(|r| r.kind == kind).map_or(0, |r| r.total as u64);
    Ok(Json(Counts {
        movie_count: of("Movie"),
        series_count: of("Series"),
        episode_count: of("Episode"),
        box_set_count: of("BoxSet"),
        artist_count: of("MusicArtist"),
        song_count: of("Audio"),
        album_count: of("MusicAlbum"),
        trailer_count: of("Trailer"),
        music_video_count: of("MusicVideo"),
        // Jellyfin sums every type, folders included: the user's library folders are items of their own.
        item_count: rows.iter().map(|r| r.total as u64).sum::<u64>() + libraries,
        ..Default::default()
    }))
}

#[derive(db::FromRow)]
struct KindCount {
    kind: String,
    total: i64,
}

/// Media segments, intros and channels: an empty page.
pub async fn empty_page() -> Json<Page> {
    Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0 })
}

/// Special features and local trailers: an empty array.
pub async fn empty_list() -> Json<Vec<Value>> {
    Json(Vec::new())
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ThemeMedia {
    theme_videos_result: OwnedPage,
    theme_songs_result: OwnedPage,
    soundtrack_songs_result: OwnedPage,
}

/// `GET /items/{id}/theme_media`: the theme videos and songs; soundtracks are not kept, as in Jellyfin.
pub async fn theme_media(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<super::extras::ThemeQuery>, server: Section<Server>) -> laravel::Result<Response> {
    let inherit = query.inherit_from_parent();
    let mut theme_videos_result = super::extras::theme_page(&user, &id, "ThemeVideo", inherit, &server.id).await?;
    let mut theme_songs_result = super::extras::theme_page(&user, &id, "ThemeSong", inherit, &server.id).await?;
    let soundtrack_songs_result = OwnedPage { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: Uuid::nil().simple().to_string() };
    // One view for both lists: their items load together, then go back to their list.
    let videos = theme_videos_result.items.len();
    let mut all = std::mem::take(&mut theme_videos_result.items);
    all.append(&mut theme_songs_result.items);
    let view = listing::view(&mut all, &user, &server.id, Shape::full()).await?;
    theme_songs_result.items = all.split_off(videos);
    theme_videos_result.items = all;
    Ok(view.scope(|| Json(ThemeMedia { theme_videos_result, theme_songs_result, soundtrack_songs_result }).into_response()))
}
