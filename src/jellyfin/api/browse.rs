mod hints;

use crate::jellyfin::api::users::UserChoice;
use crate::jellyfin::name_id::name_id;
use laravel::model::row;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use laravel::db::{self, col};
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::scoped::{Scope, Scoped};
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use larafin_settings::server_id;
use crate::jellyfin::api::items::{ItemQuery, conditions, engine_facets, find_visible, library_of, restricted, searched, visible};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::api::search::Hit;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::defaults;
use crate::jellyfin::base_item::{BaseItem, extends};
use crate::jellyfin::resources::{self, UserDataResource, parse_id};
use crate::models::{Genre, Image, Item, LazyJson, Library, NameFavorite, Person, Text, User};

/// Paging and the name search, read from the same query string as `ItemQuery`.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
pub struct Paging {
    search_term: Option<String>,
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
    name_starts_with: Option<String>,
    name_less_than: Option<String>,
    name_starts_with_or_greater: Option<String>,
    parent_id: Option<String>,
}

impl Paging {
    /// The first `limit` entries.
    pub fn first(limit: u64) -> Self {
        Paging { limit: Some(limit), ..Default::default() }
    }
}

/// The credit filters of `/persons`.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonFilter {
    #[serde(default)]
    person_types: String,
    #[serde(default)]
    exclude_person_types: String,
    appears_in_item_id: Option<String>,
    is_favorite: Option<bool>,
    #[serde(default)]
    filters: String,
}

/// A genre, music genre, artist or studio known by name, or a year, as Jellyfin's name resource.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(transform = crate::jellyfin::base_item::Kinds("Named"))]
pub struct Named {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<BaseItem<'static>>")]
    pub(crate) base: BaseItem<'static>,
    #[serde(flatten)]
    pub(crate) counts: NameCounts,
}

impl Named {
    pub(crate) fn new(kind: &'static str, id: String, name: &str, server_id: &str, user_data: Option<UserDataResource>) -> Self {
        let base = BaseItem { location_type: Some("FileSystem"), user_data, ..BaseItem::new(kind, id, name.to_owned(), server_id.to_owned(), "Unknown") };
        Named { base, counts: NameCounts::default() }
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

#[larafin_macros::serialize_extension(view = PersonView, model = Person, rename_all = "PascalCase", transform = crate::jellyfin::base_item::Kinds("Person"), clone)]
impl PersonResource {
    #[append(extends)]
    fn base(&self, view: &PersonView) -> BaseItem<'_> {
        let id = self.id.simple().to_string();
        let user_data = view.visible("UserData").then(|| name_user_data("Person", &self.name, &id, view.favorites.contains(&id)));
        let primary = self.primary();
        let image_tags = primary.map(|i| (Text::borrowed("Primary"), Image::cache_tag(i))).into_iter().collect();
        let image_blur_hashes = primary.and_then(|i| Some((Image::cache_tag(i), Text::borrowed(i.blurhash.as_deref()?))))
            .map(|(tag, hash)| BTreeMap::from([(Text::borrowed("Primary"), BTreeMap::from([(tag, hash)]))])).unwrap_or_default();
        BaseItem { location_type: Some("FileSystem"), user_data, image_tags: Some(image_tags), image_blur_hashes,
            ..BaseItem::new("Person", id, self.name.as_str(), view.server_id.clone(), "Unknown") }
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
    UserDataResource { is_favorite, ..UserDataResource::untouched(name_key(kind, name), parse_id(id).unwrap_or_default()) }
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
    let music = query.include_item_types.as_deref().is_some_and(|kinds| { let kinds = larafin_media_source::csv(kinds); !kinds.is_empty() && kinds.iter().all(|k| k.eq_ignore_ascii_case("Audio") || k.eq_ignore_ascii_case("MusicAlbum")) });
    if music {
        return Genre::id.is_in(db::table("genre_item").select(["genre_id"]).filter(col("item_id").is_in(matching.select_column(Item::id))));
    }
    let items = matching.filter(col("items.id").eq(col("genre_item.item_id")));
    db::exists(db::table("genre_item").filter(col("genre_item.genre_id").eq(col("genres.id"))).filter(db::exists(items)))
}

/// Item counts by element Id, then by kind: genres, studios and persons.
pub(crate) type Tally = HashMap<String, HashMap<String, u64>>;

/// Jellyfin's `ItemCounts` of a genre, studio or person; every field is absent unless asked for.
#[derive(Serialize, Default, schemars::JsonSchema)]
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

/// Visible episodes per series of `series` under the request's filters: what a series lends its genres and studios to.
async fn episodes_per_series(conds: Vec<db::Condition>, series: &[Uuid]) -> laravel::Result<HashMap<Uuid, u64>> {
    if series.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = conds.into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(col("kind").eq("Episode") & col("series_id").is_in(series))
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
    let series_ids: Vec<Uuid> = series.iter().map(|(_, s)| *s).collect();
    let episodes = episodes_per_series(conds, &series_ids).await?;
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
    // The item_values rows of the names find the items to read, instead of every item's studios.
    let linked = db::table("item_values").filter(col("item_values.kind").eq("studio") & col("item_values.value").is_in(names)).select(["item_id"]);
    let rows = conds.clone().into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(!col("studios").is_null() & col("id").is_in(linked))
        .select(["id", "kind", "series_id", "studios"])
        .get::<(Uuid, String, Option<Uuid>, LazyJson<Vec<String>>)>().await?;
    let wanted: HashSet<&String> = names.iter().collect();
    let own = |studios: &LazyJson<Vec<String>>| studios.iter().filter(|n| wanted.contains(n)).cloned().collect::<BTreeSet<String>>();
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
    let series_ids: Vec<Uuid> = series.keys().copied().collect();
    for (s, total) in episodes_per_series(conds, &series_ids).await? {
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
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(bound = "T: schemars::JsonSchema")]
pub struct NameDetail<T> {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<T>")]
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
    let rules = crate::models::current_sort_rules().await?;
    // Jellyfin dates a name by its metadata folder, made during the first scan: the oldest item here.
    // The oldest item costs a scan of the items: cached a minute.
    // shortcut: a name dated by a scan that adds an older item shows the old date up to a minute late.
    let first: Option<laravel::time::Timestamp> =
        laravel::cache::store("memory")?.remember("jellyfin.first_created", 1.minutes(), || async { db::table("items").min("created_at").await }).await?;
    let date_created = first.map_or_else(|| resources::NEVER.to_owned(), |d| d.to_string());
    Ok(NameDetail { resource, etag: crate::jellyfin::name_id::etag(&format!("{name}{date_created}")), date_created, can_delete: false, can_download: false,
        sort_name: rules.key(name), chapters: Vec::new(), external_urls: Vec::new(), enable_media_source_display: true, provider_ids: HashMap::new(), parent_id: None,
        people: Vec::new(), studios: Vec::new(), genre_items: Vec::new(), genres: Vec::new(), remote_trailers: Vec::new(), taglines: Vec::new(), tags: Vec::new(),
        locked_fields: Vec::new(), local_trailer_count: 0, special_feature_count: 0, play_access: "Full", lock_data: false })
}

/// `GET /genres`: genres with at least one item matching the filters, by name.
pub async fn genres(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, query: Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    let counted = counts_asked(&query, &shape);
    // A parent that is a music library lists its genres as Jellyfin's GetMusicGenres does.
    let music = match query.parent_id.as_deref().and_then(parse_id) {
        Some(parent) => library_of(parent).await?.is_some_and(|(l, path)| path.is_none() && matches!(l.kind.as_str(), "music" | "musicvideos")),
        None => false,
    };
    genres_of(auth, query, page, shape, counted, if music { "MusicGenre" } else { "Genre" }).await
}

/// Whether a name passes the name bounds of `page`, compared by sort key as Jellyfin compares a name's SortName.
fn within_bounds(name: &str, page: &Paging, rules: &crate::models::SortRules) -> bool {
    let sort = rules.key(name);
    page.name_starts_with.as_deref().filter(|p| !p.is_empty()).is_none_or(|p| sort.starts_with(&rules.filter(p)) || sort.starts_with(&p.to_lowercase()))
        && page.name_starts_with_or_greater.as_deref().filter(|b| !b.is_empty()).is_none_or(|b| sort >= rules.filter(b))
        && page.name_less_than.as_deref().filter(|b| !b.is_empty()).is_none_or(|b| sort < rules.filter(b))
}

/// Whether a genre name passes the term and the bounds of `page`: the term by search key.
fn named_by(name: &str, page: &Paging, rules: &crate::models::SortRules) -> bool {
    page.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty()).is_none_or(|t| Item::search_key(name).contains(&Item::search_key(t)))
        && within_bounds(name, page, rules)
}

/// The ids of the genres named by `page`'s term or bounds, when it has any: the genres are filtered by name, not their items.
async fn named_genres(page: &Paging) -> laravel::Result<Option<Vec<Uuid>>> {
    let rules = crate::models::current_sort_rules().await?;
    let filtered = page.search_term.is_some() || page.name_starts_with.is_some() || page.name_starts_with_or_greater.is_some() || page.name_less_than.is_some();
    if !filtered {
        return Ok(None);
    }
    Ok(Some(all_genres().await?.into_iter().filter(|(_, name)| named_by(name, page, &rules)).map(|(id, _)| id).collect()))
}

/// Genres of `kind` ("Genre" or "MusicGenre") with an item matching the filters, by name, as Jellyfin's GetGenres lists them.
async fn genres_of(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, counted_asked: bool, kind: &'static str) -> laravel::Result<Json<Page<Named>>> {
    let (favorite, query) = query.take_favorite();
    // The items filter by the item query alone: the search term and name bounds are the genres' own.
    let mut items = query.clone();
    (items.search_term, items.name_starts_with, items.name_starts_with_or_greater, items.name_less_than) = (None, None, None, None);
    let scope = match engine_facets(&user, &items, &["genres"]).await? {
        Some(mut facets) => Genre::name.is_in(facets.remove("genres").unwrap_or_default()),
        None => tagging(conditions(&user, &items).await?.into_iter().fold(Item::query(), |q, c| q.filter(c)), &items),
    };
    let mut base = Genre::query().filter(scope);
    if let Some(favorite) = favorite {
        let ids = favorite_uuids(&favorite_names(&user).await?);
        base = base.filter(if favorite { Genre::id.is_in(ids) } else { Genre::id.is_not_in(ids) });
    }
    if let Some(ids) = named_genres(&page).await? {
        base = base.filter(Genre::id.is_in(ids));
    }
    // Only the name is sorted on; the other SortBy fields do not order genres.
    let descending = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default()).first().is_some_and(|o| o == "Descending");
    let counted = base.clone();
    let start_index = page.start_index;
    let found = base.order_by(if descending { col("genres.name").desc() } else { col("genres.name").asc() }).offset(start_index);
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
        Named { counts: NameCounts::of(tally.as_ref(), &id), ..Named::new(kind, id, &g.name, server_id(), None) }
    }).collect();
    Ok(Json(Page { items, total_record_count, start_index, owner_id: None }))
}

/// `GET /genres/{name}`: one genre with its counts; an unknown name is a genre without items, as Jellyfin makes one.
pub async fn genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, name: Params<String>, query: Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    genre_of("Genre", auth, name, query).await
}

/// A genre by its name, or by its slug: `-` stands for the `&`, `/` or `?` of the name, as Jellyfin's `GetItemFromSlugName` tries them.
async fn genre_named(name: &str) -> laravel::Result<Option<Genre>> {
    let mut candidates = vec![name.to_owned()];
    if name.contains('-') {
        candidates.extend(['&', '/', '?'].map(|sep| name.replace('-', &sep.to_string())));
    }
    for candidate in candidates {
        if let Some(genre) = Genre::query().filter(Genre::name.eq(candidate)).first().await? {
            return Ok(Some(genre));
        }
    }
    Ok(None)
}

/// A genre answering as `kind` ("Genre" or "MusicGenre"), keyed `kind-name` like Jellyfin keys it.
async fn genre_of(kind: &'static str, Authenticated(user): Authenticated<User>, Params(name): Params<String>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let (id, name) = match genre_named(&name).await? {
        Some(genre) => (genre.id, genre.name),
        None => {
            // As Jellyfin's CreateItemByName, the genre is kept once asked for, with no item yet.
            let id = name_id("Genre", &name);
            Genre::insert(std::iter::once(row!(Genre { id, name: name.clone() }))).await?;
            (id, name)
        }
    };
    let tally = genre_counts(&user, &query, &[id]).await?;
    let id_text = id.simple().to_string();
    let favorite = favorite_names(&user).await?.contains(&id_text);
    let resource = Named { counts: NameCounts::of(Some(&tally), &id_text), ..Named::new(kind, id_text.clone(), &name, server_id(), Some(name_user_data(kind, &name, &id_text, favorite))) };
    Ok(Json(name_detail(resource, &name).await?))
}

/// `GET /music_genres`: the genres of the items matching the filters, as `MusicGenre`.
pub async fn music_genres(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, query: Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    // Jellyfin counts a music genre's items only when asked.
    let counted = shape.has("ItemCounts");
    genres_of(auth, query, page, shape, counted, "MusicGenre").await
}

/// `GET /music_genres/{name}`: one genre as `MusicGenre`.
pub async fn music_genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, name: Params<String>, query: Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    genre_of("MusicGenre", auth, name, query).await
}

/// `GET /artists`: the music artists by name.
pub async fn artists(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    artist_page(&user, query, page, shape, server_id(), false).await
}

/// `GET /artists/album_artists`: the music artists that have an album.
pub async fn album_artists(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    artist_page(&user, query, page, shape, server_id(), true).await
}

async fn artist_page(user: &User, query: ItemQuery, page: Paging, shape: Shape, server_id: &str, with_album: bool) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let mut conds = conditions(user, &query).await?;
    if with_album {
        // Jellyfin's album artists are the names in the album-artist lists of the items the query lets through.
        let names: HashSet<String> = conds.iter().cloned().fold(Item::query(), |q, c| q.filter(c)).pluck(Item::album_artist_list).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
        conds.push(Item::name.is_in(names.into_iter().collect::<Vec<String>>()));
    } else {
        // Jellyfin's artists are those of the tracks; an album's `Various Artists` is no artist of its own.
        // No `distinct()`: a JSON column has no equality in Postgres, so the names are deduplicated here.
        let names: HashSet<String> = Item::query().filter(Item::kind.eq("Audio")).pluck(Item::artists).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
        conds.push(Item::name.is_in(names.into_iter().collect::<Vec<String>>()));
    }
    conds.push(Item::kind.eq("MusicArtist"));
    if let Some(term) = page.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        conds.push(Item::search_name.contains(Item::search_key(term)));
    }
    let base = conds.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let start_index = page.start_index;
    let found = listing::eager(base.order_by(Item::sort_name).offset(start_index), &shape, user);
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
    type TrackRow = (Option<LazyJson<Vec<String>>>, Option<i64>);
    let tracks: Vec<TrackRow> = match of_page {
        Some(of_page) => Item::query().filter(Item::kind.eq("Audio") & of_page).get().await?.into_iter().map(|t| (t.artists, t.duration_ticks)).collect(),
        None => Vec::new(),
    };
    let mut run_ticks: HashMap<String, i64> = HashMap::new();
    for (names, ticks) in tracks {
        for name in names.into_iter().flat_map(|j| j.value().clone()) {
            *run_ticks.entry(name).or_default() += ticks.unwrap_or(0);
        }
    }
    view.artist_run_ticks = artists.iter().filter_map(|a| run_ticks.get(&a.name).map(|t| (a.id, *t))).collect();
    Ok(Scoped(view, Page { items: artists.into_iter().map(ItemResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// `GET /artists/{name}`: one music artist; an unknown name is an artist without items, as Jellyfin makes one.
pub async fn artist(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>) -> laravel::Result<UseApi<Response, Json<ItemResource>>> {
    let user = choice.user(me).await?;
    let Some(mut item) = listing::eager(Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.eq(&name)), &Shape::full(), &user).first().await? else {
        let id = crate::jellyfin::name_id::name_id("MusicArtist", &name);
        let resource = Named { counts: NameCounts::of(Some(&Tally::new()), ""), ..Named::new("MusicArtist", id.simple().to_string(), &name, server_id(), Some(name_user_data("Artist", &name, &id.simple().to_string(), false))) };
        return Ok(Json(name_detail(resource, &name).await?).into_response().into());
    };
    // Jellyfin counts the items carrying the name as artist or album artist: the tracks, and the albums.
    let named = Item::artists.json_contains(name.as_str()) | Item::album_artist_list.json_contains(name.as_str());
    let visible = super::access::visible(&user).await?;
    // A track also counts for the album artists of its album, as Jellyfin gives it them.
    let album_of_artist = Item::query().filter(Item::kind.eq("MusicAlbum") & Item::album_artist_list.json_contains(name.as_str()));
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & named.clone() & visible.clone()).count().await?;
    let songs = Item::query().filter(Item::kind.eq("Audio") & (Item::artists.json_contains(name.as_str()) | Item::parent_id.is_in(album_of_artist.select_column(Item::id))) & visible).count().await?;
    let mut view = listing::view(std::slice::from_mut(&mut item), &user, server_id(), Shape::full()).await?;
    view.artist_counts.insert(item.id, (songs, albums));
    Ok(view.scope(|| Json(ItemResource(item)).into_response()).into())
}

/// `GET /persons`: every person, by name, with a primary image tag when one is stored.
pub async fn persons(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(page): Query<Paging>, Query(filter): Query<PersonFilter>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<PersonView, Page<PersonResource>>> {
    let user = choice.user(me).await?;
    let favorites = favorite_names(&user).await?;
    let mut base = Person::query();
    let credited = |c: db::Condition| Person::id.is_in(db::table("item_person").select(["person_id"]).filter(c));
    let (types, excluded) = (larafin_media_source::csv(&filter.person_types), larafin_media_source::csv(&filter.exclude_person_types));
    if !types.is_empty() {
        base = base.filter(credited(col("kind").is_in(types)));
    }
    if !excluded.is_empty() {
        base = base.filter(credited(col("kind").is_not_in(excluded)));
    }
    if let Some(item) = filter.appears_in_item_id.as_deref().and_then(parse_id) {
        base = base.filter(credited(col("item_id").eq(item)));
    }
    let favorite = filter.is_favorite.or(larafin_media_source::csv(&filter.filters).iter().any(|f| f == "IsFavorite").then_some(true));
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
    let start_index = page.start_index;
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
    let view = PersonView { server_id: server_id().to_owned(), favorites, user_data: shape.user_data(), tally };
    Ok(Scoped(view, Page { items: people.into_iter().map(PersonResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// `GET /persons/{name}`: one person, or 404.
pub async fn person(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>) -> laravel::Result<Scoped<PersonView, PersonResource>> {
    let user = choice.user(me).await?;
    let person = Person::query().filter(Person::name.eq(name)).first_or_fail().await?;
    let view = PersonView { server_id: server_id().to_owned(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
    Ok(Scoped(view, PersonResource(person)))
}

/// `excludeArtistIds` of the similar items: the artists whose albums and tracks are left out.
#[laravel::query]
#[derive(schemars::JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct SimilarQuery {
    exclude_artist_ids: Option<String>,
}

/// `GET /items/{id}/similar`: as Jellyfin 12.4's local providers. A movie or trailer ranks items by shared genres,
/// tags, studios, directors and actors; a series, album, artist or track takes random items of its kind that share
/// a genre or a tag; anything else has none.
pub async fn similar(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(page): Query<Paging>, Query(shape): Query<Shape>, Query(exclude): Query<SimilarQuery>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    let item = find_visible(id, &user).await?.or_abort(404)?;
    // Bounded: the ranking keeps `3 × limit` candidates.
    let limit = page.limit.unwrap_or(50).min(1_000) as usize;
    let mut found = match item.kind.as_str() {
        "Movie" | "Trailer" => ranked(&item, &user, limit).await?,
        "Series" | "MusicAlbum" | "MusicArtist" | "Audio" => {
            let own: Vec<Uuid> = db::table("genre_item").filter(col("item_id").eq(id)).pluck("genre_id").await?;
            let tags = item.tags.as_ref().map(|t| t.value().clone()).unwrap_or_default();
            let mut shared = (!own.is_empty()).then(|| Item::id.is_in(db::table("genre_item").select(["item_id"]).filter(col("genre_id").is_in(own))));
            for tag in &tags {
                let has = Item::tags.json_contains(tag.as_str());
                shared = Some(match shared { Some(c) => c | has, None => has });
            }
            let Some(shared) = shared else { return Ok(Scoped(listing::view(&mut [], &user, server_id(), shape).await?, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None })) };
            let mut query = Item::query().filter(Item::kind.eq(item.kind.as_str()) & Item::id.ne(id) & Item::primary_version_id.is_null() & shared);
            // Jellyfin leaves out the tracks and albums whose artists or album artists are excluded; artists are kept by name here.
            let artists = resources::csv_ids(exclude.exclude_artist_ids.as_deref().unwrap_or_default());
            if !artists.is_empty() {
                for name in Item::query().filter(Item::id.is_in(artists)).pluck(Item::name).await? {
                    query = query.filter(!(Item::artists.json_contains(name.as_str()) | Item::album_artist_list.json_contains(name.as_str())));
                }
            }
            if restricted(&user) {
                query = query.filter(visible(&user).await?);
            }
            query.order_by(db::random()).limit(limit as u64).get().await?
        }
        _ => Vec::new(),
    };
    found.truncate(limit);
    let total_record_count = found.len() as u64;
    let view = listing::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

/// IntroProviders: the videos the `intros` extensions play before an item, those the user may see, in their order.
pub async fn intros(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    find_visible(id, &user).await?.or_abort(404)?;
    let ids = crate::extensions::calls::intros(id, user.id).await;
    let mut found = Vec::new();
    for intro in ids {
        if let Some(item) = find_visible(intro, &user).await? {
            found.push(item);
        }
    }
    let total_record_count = found.len() as u64;
    let view = listing::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

pub async fn intros_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, shape: Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    intros(user, Query(UserChoice::default()), Params(id), shape).await
}

/// MovieSimilarItemsProvider: weights per shared value, the best `3 × limit` kept before the kind and access filters.
/// One statement scores them: a row per shared genre (10), tag (5), studio (5), director (50) or actor (15), summed per item.
pub(crate) async fn ranked(item: &Item, user: &User, limit: usize) -> laravel::Result<Vec<Item>> {
    // Jellyfin ranks only the wanted kinds: episodes sharing an actor would crowd the movies out.
    let kinds = || Item::kind.is_in(["Movie", "Trailer", "LiveTvProgram"]) & Item::primary_version_id.is_null();
    let mut branches = vec![
        db::table("genre_item").filter(col("genre_id").is_in(db::table("genre_item").select(["genre_id"]).filter(col("item_id").eq(item.id)))).select([col("item_id").alias("cand"), db::raw!("10").alias("w")]),
        db::table("item_person").filter(col("person_id").is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").eq(item.id) & col("kind").is_in(["Director"])))).select([col("item_id").alias("cand"), db::raw!("50").alias("w")]),
        db::table("item_person").filter(col("person_id").is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").eq(item.id) & col("kind").is_in(["Actor", "GuestStar"])))).select([col("item_id").alias("cand"), db::raw!("15").alias("w")]),
    ];
    if let Some(tags) = item.tags.as_ref().map(|t| t.value().clone()).filter(|t| !t.is_empty()) {
        branches.push(db::table("item_values").filter(col("kind").eq("tag") & col("value").is_in(tags)).select([col("item_id").alias("cand"), db::raw!("5").alias("w")]));
    }
    if let Some(studios) = item.studios.as_ref().map(|s| s.value().clone()).filter(|s| !s.is_empty()) {
        branches.push(db::table("item_values").filter(col("kind").eq("studio") & col("value").is_in(studios)).select([col("item_id").alias("cand"), db::raw!("5").alias("w")]));
    }
    // The kind filter joins before the grouping: the LIMIT must count only candidates of the wanted kinds.
    let best: Vec<Uuid> = db::table(db::sub(db::union_all(branches), "scored"))
        .join("items", col("items.id").eq(col("scored.cand")))
        .select([col("scored.cand").alias("id"), db::raw!("sum(scored.w)").alias("score")])
        .filter(kinds() & col("scored.cand").ne(item.id))
        .group_by(["scored.cand"])
        .order_by(db::raw!("sum(scored.w)").desc())
        .order_by(col("scored.cand"))
        .limit((limit * 3) as u64)
        .get::<(Uuid, i64)>()
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let rank: HashMap<Uuid, usize> = best.iter().enumerate().map(|(n, i)| (*i, n)).collect();
    let mut query = Item::query().filter(Item::id.is_in(best) & kinds());
    if restricted(user) {
        query = query.filter(visible(user).await?);
    }
    let mut items = query.get().await?;
    items.sort_by_key(|i| rank[&i.id]);
    Ok(items)
}

pub use hints::{SearchHint, SearchHints, hints};

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Filters {
    genres: Vec<String>,
    tags: Vec<String>,
    official_ratings: Vec<String>,
    years: Vec<i32>,
}

/// `GET /items/filters`: the genres, official ratings and years of the items under a parent.
pub async fn filters(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Filters>> {
    let user = choice.user(me).await?;
    if let Some(mut facets) = engine_facets(&user, &query, &["genres", "official_rating", "tags", "year"]).await? {
        let mut values = |field: &str| facets.remove(field).unwrap_or_default();
        // The genres come in the database's order, as SQL sorts them; the ratings and years by value.
        let genres = Genre::query().filter(Genre::name.is_in(values("genres"))).order_by(Genre::name).pluck(Genre::name).await?;
        let mut official_ratings: Vec<String> = values("official_rating").into_iter().filter(|r| !r.is_empty()).collect();
        official_ratings.sort_unstable();
        let mut years: Vec<i32> = values("year").iter().filter_map(|y| y.parse().ok()).filter(|y| *y > 0).collect();
        years.sort_unstable();
        return Ok(Json(Filters { genres, tags: distinct_tags(values("tags").iter().map(String::as_str)), official_ratings, years }));
    }
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // Independent reads: joined, they go down the connection's pipeline together.
    let (genres, ratings, tags, years) = tokio::try_join!(
        Genre::query().filter(tagging(matching.clone(), &query)).order_by(Genre::name).pluck(Genre::name),
        matching.clone().filter(!Item::official_rating.is_null() & !Item::official_rating.eq("")).distinct().order_by(Item::official_rating).pluck(Item::official_rating),
        matching.clone().filter(!Item::tags.is_null()).pluck(Item::tags),
        matching.clone().filter(!Item::year.is_null()).distinct().order_by(Item::year).pluck(Item::year),
    )?;
    let ratings: Vec<String> = ratings.into_iter().flatten().collect();
    let years: Vec<i32> = years.into_iter().flatten().filter(|y| *y > 0).collect();
    Ok(Json(Filters { genres, tags: distinct_tags(tags.iter().flatten().flat_map(|list| list.iter()).map(String::as_str)), official_ratings: ratings, years }))
}

/// Jellyfin groups tags by clean value and shows the smallest spelling of each, sorted.
pub(crate) fn distinct_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found = std::collections::BTreeMap::<String, String>::new();
    for tag in tags {
        found.entry(Item::search_key(tag)).and_modify(|t| if tag < t.as_str() { tag.clone_into(t) }).or_insert_with(|| tag.to_owned());
    }
    let mut tags: Vec<String> = found.into_values().collect();
    tags.sort_unstable();
    tags
}

/// Distinct studio names of the items matching `query`, sorted.
pub(crate) async fn studio_names(conds: Vec<db::Condition>) -> laravel::Result<std::collections::BTreeSet<String>> {
    // Deduped here: a distinct over item_values costs Postgres an index probe per item and a collated sort (3x the read).
    let lists: Vec<Option<LazyJson<Vec<String>>>> = conds.into_iter().fold(Item::query(), |q, c| q.filter(c)).filter(!Item::studios.is_null()).pluck(Item::studios).await?;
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
pub async fn studios(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let rules = crate::models::current_sort_rules().await?;
    let user = choice.user(me).await?;
    let (favorite, query) = query.take_favorite();
    let studios = match engine_facets(&user, &query, &["studios"]).await? {
        Some(mut facets) => facets.remove("studios").unwrap_or_default().into_iter().collect(),
        None => studio_names(conditions(&user, &query).await?).await?,
    };
    let favorites = favorite_names(&user).await?;
    let term = page.search_term.as_deref().map(str::to_lowercase);
    let names: Vec<String> = studios.into_iter().filter(|n| term.as_ref().is_none_or(|t| n.to_lowercase().contains(t)) && within_bounds(n, &page, &rules))
        .filter(|n| favorite.is_none_or(|f| favorites.contains(&resources::studio_id(n)) == f)).collect();
    let start_index = page.start_index;
    let window: Vec<String> = names.iter().skip(start_index as usize).take(page.limit.unwrap_or(u64::MAX) as usize).cloned().collect();
    let tally = if counts_asked(&query, &shape) { Some(studio_counts(&user, &query, &window).await?) } else { None };
    let items = window.iter().map(|n| {
        let id = resources::studio_id(n);
        Named { counts: NameCounts::of(tally.as_ref(), &id), ..Named::new("Studio", id.clone(), n, server_id(), shape.user_data().then(|| name_user_data("Studio", n, &id, favorites.contains(&id)))) }
    }).collect();
    Ok(Json(Page { items, total_record_count: names.len() as u64, start_index, owner_id: None }))
}

/// `GET /studios/{name}`: one studio with its counts; an unknown name is a studio without items, as Jellyfin makes one.
pub async fn studio(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let user = choice.user(me).await?;
    let id = resources::studio_id(&name);
    let favorite = favorite_names(&user).await?.contains(&id);
    let tally = studio_counts(&user, &query, std::slice::from_ref(&name)).await?;
    let user_data = Some(name_user_data("Studio", &name, &id, favorite));
    let resource = Named { counts: NameCounts::of(Some(&tally), &id), ..Named::new("Studio", id, &name, server_id(), user_data) };
    Ok(Json(name_detail(resource, &name).await?))
}

#[derive(Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Counts {
    artist_count: u64,
    program_count: u64,
    trailer_count: u64,
    game_count: u64,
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
pub async fn counts(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Counts>> {
    let user = choice.user(me).await?;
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
        program_count: of("Program"),
        game_count: of("Game"),
        book_count: of("Book"),
        // Jellyfin sums every type, folders included: the user's library folders are items of their own.
        item_count: rows.iter().map(|r| r.total as u64).sum::<u64>() + libraries,
    }))
}

#[derive(db::FromRow)]
struct KindCount {
    kind: String,
    total: i64,
}

/// Media segments, intros and channels: an empty page.
pub async fn empty_page(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<ItemResource>>> {
    choice.user(me).await?;
    Ok(Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: None }))
}

/// Special features and local trailers: an empty array.
pub async fn empty_list() -> Json<Vec<String>> {
    Json(Vec::new())
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ThemeMedia {
    theme_videos_result: Page<ItemResource>,
    theme_songs_result: Page<ItemResource>,
    soundtrack_songs_result: Page<ItemResource>,
}

/// `GET /items/{id}/theme_media`: the theme videos and songs; soundtracks are not kept, as in Jellyfin.
pub async fn theme_media(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<super::extras::ThemeQuery>) -> laravel::Result<Scoped<ItemView, ThemeMedia>> {
    let mut theme_videos_result = super::extras::theme_page(&user, &id, "ThemeVideo", &query, server_id()).await?;
    let mut theme_songs_result = super::extras::theme_page(&user, &id, "ThemeSong", &query, server_id()).await?;
    let soundtrack_songs_result = Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: Some(Uuid::nil().simple().to_string()) };
    // One view for both lists: their items load together, then go back to their list.
    let videos = theme_videos_result.items.len();
    let mut all = std::mem::take(&mut theme_videos_result.items);
    all.append(&mut theme_songs_result.items);
    let view = listing::view(&mut all, &user, server_id(), Shape::full()).await?;
    theme_songs_result.items = all.split_off(videos);
    theme_videos_result.items = all;
    Ok(Scoped(view, ThemeMedia { theme_videos_result: theme_videos_result.map(ItemResource), theme_songs_result: theme_songs_result.map(ItemResource), soundtrack_songs_result: soundtrack_songs_result.map(ItemResource) }))
}
