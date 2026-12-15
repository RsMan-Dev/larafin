//! Small Jellyfin routes: years, ancestors, downloads, special features and local trailers, the legacy playing reports, the clock and client logs.

use crate::jellyfin::api::users::UserChoice;
use std::collections::HashMap;
use laravel::str::Uuid;

use laravel::axum::body::Bytes;
use laravel::db::Condition;
use laravel::http::NoContent;
use crate::openapi::UseApi;
use crate::prelude::*;
use serde::Serialize;

use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::item_attributes::ItemView;
use crate::config::server::server_id;
use crate::jellyfin::api::browse::{self, Named, Paging, name_user_data};
use crate::jellyfin::api::items::{self, ItemQuery, View, conditions, engine_facets, restricted};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::resources::{self, NameId, parse_id};
use crate::jellyfin::{auth, media, strings};
use crate::models::{Activity, Event, Genre, Item, LazyJson, Library, Playback, User, UserItem};

/// A year as a `Named`, with the placeholder user data Jellyfin gives it.
pub(crate) fn year_resource(year: i32, server_id: &str) -> Named {
    let (name, id) = (year.to_string(), name_id("Year", &year.to_string()).simple().to_string());
    Named::new("Year", id.clone(), &name, server_id, Some(name_user_data("Year", &name, &id, false)))
}

/// `GET /years`: the distinct years of the matching items, newest first.
pub async fn years(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, Query(page): Query<Paging>) -> laravel::Result<Json<Page<Named>>> {
    let user = choice.user(me).await?;
    // Jellyfin lists the years of a parent recursively unless told otherwise.
    query.recursive.get_or_insert(true);
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // Jellyfin sorts ascending when a SortBy comes without SortOrder; without SortBy it leaves them unsorted, newest first here.
    let ascending = query.sort_by.is_some() && query.sort_order.as_deref().unwrap_or("Ascending").starts_with("Ascending");
    let order = if ascending { Item::year.asc() } else { Item::year.desc() };
    let years: Vec<i32> = matching.filter(!Item::year.is_null()).distinct().order_by(order).pluck(Item::year).await?.into_iter().flatten().filter(|y| *y > 0).collect();
    let start = page.start_index as usize;
    let items = years.iter().skip(start).take(page.limit.map_or(usize::MAX, |l| l as usize)).map(|y| year_resource(*y, server_id())).collect();
    Ok(Json(Page { items, total_record_count: years.len() as u64, start_index: start as u64, owner_id: None }))
}

/// `GET /years/{year}`: any year above zero, as Jellyfin makes one when asked, with the counts of its items.
pub async fn year(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(year): Params<i32>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<browse::NameDetail<Named>>> {
    let user = choice.user(me).await?;
    if year <= 0 {
        return Err(laravel::abort(400));
    }
    let related = ["Audio", "Episode", "Movie", "LiveTvProgram", "MusicAlbum", "MusicArtist", "MusicVideo", "Series", "Trailer"];
    let rows = conditions(&user, &query).await?.into_iter().fold(laravel::db::table("items"), |q, c| q.filter(c))
        .filter(laravel::db::col("year").eq(year) & laravel::db::col("kind").is_in(related))
        .group_by(["kind"]).select(("kind", laravel::db::col("*").count().alias("total"))).get::<(String, i64)>().await?;
    let resource = year_resource(year, server_id());
    let tally = HashMap::from([(resource.base.id.to_string(), rows.into_iter().map(|(kind, n)| (kind, n as u64)).collect())]);
    let resource = Named { counts: browse::NameCounts::of(Some(&tally), &resource.base.id.to_string()), ..resource };
    Ok(Json(browse::name_detail(resource, &year.to_string()).await?))
}

/// The year whose id is `id`, if `user` may see one of its items. A year's id is a hash of its name, so the distinct
/// years, versions included, are matched one by one.
pub(crate) async fn visible_year(user: &User, id: Uuid) -> laravel::Result<Option<i32>> {
    // shortcut: a year first stored in the last minute answers 404 until the cache expires; forget it on writes if that matters.
    let years: Vec<i32> = laravel::cache::store("memory")?.remember("jellyfin.years", 1.minutes(), || async {
        Ok(Item::query().filter(!Item::year.is_null()).distinct().pluck(Item::year).await?.into_iter().flatten().collect::<Vec<i32>>())
    }).await?;
    let Some(year) = years.into_iter().find(|y| name_id("Year", &y.to_string()) == id) else { return Ok(None) };
    let mut visible = Item::query().filter(Item::year.eq(year));
    if restricted(user) {
        visible = visible.filter(super::items::visible(user).await?);
    }
    Ok(visible.exists().await?.then_some(year))
}

/// What `GET /items/suggestions` reads: Jellyfin's `mediaType` and `type` filters, a window and whether to count.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionQuery {
    media_type: Option<String>,
    r#type: Option<String>,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
    #[serde(default)]
    enable_total_record_count: bool,
}

/// `GET /items/suggestions`: items of any kind the filters allow, played or not, at random, as `SuggestionsController`.
pub async fn suggestions(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<SuggestionQuery>) -> laravel::Result<Scoped<ItemView, Page<Item>>> {
    let user = choice.user(me).await?;
    let filters = ItemQuery::of_kinds(query.r#type.clone().filter(|t| !t.is_empty()), query.media_type.clone());
    let matching = conditions(&user, &filters).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = matching.clone();
    let start_index = query.start_index;
    let random = listing::eager(matching.order_by(laravel::db::random()).offset(start_index), &Shape::full_with_sources(), &user);
    let mut items = match query.limit {
        Some(limit) => random.limit(limit),
        None => random,
    }
    .get()
    .await?;
    let total_record_count = if query.enable_total_record_count { listing::total(&counted, start_index, query.limit, items.len()).await? } else { start_index + items.len() as u64 };
    let view = listing::view(&mut items, &user, server_id(), Shape::full_with_sources()).await?;
    Ok(Scoped(view, Page { items, total_record_count, start_index, owner_id: None }))
}

/// The id of the user's root folder, parent of the libraries.
pub(crate) fn root_id() -> String {
    auth::hash("root")[..32].to_owned()
}

/// `GET /items/root`: the user's root folder, parent of the library views.
pub async fn root(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<View>> {
    let user = choice.user(me).await?;
    Ok(Json(root_folder(&user, server_id()).await?))
}

async fn root_folder(user: &User, server_id: &str) -> laravel::Result<View> {
    let first = Library::query().order_by(Library::created_at).first().await?;
    let created = first.map(|l| l.created_at.to_string()).unwrap_or_default();
    // The children are the libraries the user may open.
    let libraries = match super::access::library_rule(user) {
        Some((true, ids)) => Library::query().filter(Library::id.is_not_in(ids)),
        Some((false, ids)) => Library::query().filter(Library::id.is_in(ids)),
        None => Library::query(),
    };
    let mut root = items::folder(root_id(), "Media Folders", "UserRootFolder", None, created, libraries.count().await? as i64, server_id);
    root.parent_id = Some(None);
    Ok(root)
}

/// An ancestor is an item resource, a library or the root folder.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Ancestor {
    Item(Box<Item>),
    Folder(Box<View>),
}

/// `GET /items/{id}/ancestors`: parents up to the library then the root folder, nearest first.
pub async fn ancestors(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<Ancestor>>> {
    let user = choice.user(me).await?;
    let mut item = crate::jellyfin::api::items::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    let mut parents = Vec::new();
    // An episode names its season and its series: one query reads both.
    let near: Vec<Uuid> = [item.parent_id, item.series_id].into_iter().flatten().collect();
    let mut known: HashMap<Uuid, Item> = if near.is_empty() { HashMap::new() } else { Item::query().filter(Item::id.is_in(&near)).get().await?.into_iter().map(|i| (i.id, i)).collect() };
    while let Some(parent) = item.parent_id.or(item.series_id.filter(|s| *s != item.id && item.kind == "Season")) {
        let found = match known.remove(&parent) { Some(found) => Some(found), None => Item::find(parent).await? };
        let Some(found) = found else { break };
        parents.push(found.clone());
        item = found;
    }
    let view = listing::view(&mut parents, &user, server_id(), Shape::full()).await?;
    let mut out: Vec<Ancestor> = parents.into_iter().map(|i| Ancestor::Item(Box::new(i))).collect();
    if let Some(library) = item.library_id.map(Library::find)
        && let Some(library) = library.await? {
            let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await?;
            out.push(Ancestor::Folder(Box::new(items::view(&library, children as i64, server_id()))));
        }
    out.push(Ancestor::Folder(Box::new(aggregate_folder(server_id()).await?)));
    Ok(Scoped(view, out))
}

/// Jellyfin's root AggregateFolder, the last ancestor of a library. Its id is derived from the server's root path, which
/// this server does not have, so it is the hash of the kind.
async fn aggregate_folder(server_id: &str) -> laravel::Result<View> {
    let created = Library::query().order_by(Library::created_at).first().await?.map(|l| l.created_at.to_string()).unwrap_or_default();
    let libraries = Library::query().count().await?;
    let mut root = items::folder(auth::hash("AggregateFolder")[..32].to_owned(), "Root", "AggregateFolder", None, created, libraries as i64, server_id);
    root.parent_id = Some(None);
    Ok(root)
}

/// `GET /items/{id}/download`: the stored file as an attachment, for users allowed to download.
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    if !resources::policy(&user).enable_content_downloading {
        return Err(laravel::abort(403));
    }
    let item = visible(&user, &id).await?;
    if !super::listing::leaf(&item) {
        return Err(laravel::abort(400));
    }
    let device = auth::device(&request).await?;
    let name = strings::server("UserDownloadingItemWithValues", &[&user.name, &item.name]).await?;
    let overview = strings::server("AppDeviceValues", &[&device.app_name, &device.device_name]).await?;
    Activity::log("UserDownloadingContent", name, Some(overview), Some(user.id), Some(item.id)).await?;
    let file = item.path.as_deref().and_then(|p| p.rsplit('/').next()).unwrap_or_default().replace('"', "");
    let encoded: String = file.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let ascii: String = file.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '_' }).collect();
    Ok(item.stream()?.with_header("content-disposition", format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")).into())
}

/// `GET /items/{id}/file`
pub async fn file(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<UseApi<Response, media::Video>> {
    visible(&user, &id).await?.stream().map(Into::into)
}

/// The item, if this user may see it; Jellyfin answers 404 for one hidden by policy or parental rating.
pub(crate) async fn visible(user: &User, id: &str) -> laravel::Result<Item> {
    let item = Item::query().with(Item::media).find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    if !super::items::may_see(user, &item).await? {
        return Err(laravel::abort(404));
    }
    Ok(item)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeQuery {
    #[serde(default)]
    inherit_from_parent: bool,
    sort_by: Option<String>,
    sort_order: Option<String>,
}

impl ThemeQuery {
    pub(crate) fn inherit_from_parent(&self) -> bool {
        self.inherit_from_parent
    }
}

/// `GET /items/{id}/theme_songs`
pub async fn theme_songs(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<ThemeQuery>) -> laravel::Result<Scoped<ItemView, Page>> {
    let user = choice.user(me).await?;
    theme_response(&user, &id, "ThemeSong", &query, server_id()).await
}

/// `GET /items/{id}/theme_videos`
pub async fn theme_videos(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<ThemeQuery>) -> laravel::Result<Scoped<ItemView, Page>> {
    let user = choice.user(me).await?;
    theme_response(&user, &id, "ThemeVideo", &query, server_id()).await
}

/// `theme_page` answered with its items loaded and shown in full.
async fn theme_response(user: &User, id: &str, extra_type: &str, query: &ThemeQuery, server_id: &str) -> laravel::Result<Scoped<ItemView, Page>> {
    let mut page = theme_page(user, id, extra_type, query, server_id).await?;
    let view = listing::view(&mut page.items, user, server_id, Shape::full()).await?;
    Ok(Scoped(view, page))
}

/// Jellyfin's id of the AggregateFolder root, the top of every item's parents.
const AGGREGATE_ROOT_ID: &str = "f27caa37e5142225cceded48f6553502";

/// The item's extras of one theme type, else with `inherit` those of its nearest parent having some, as
/// `LibraryController.GetThemeSongs`; the owner is where the walk stopped.
/// The items come unloaded: the caller loads their view (`listing::view`) before writing them.
pub(crate) async fn theme_page(user: &User, id: &str, extra_type: &str, query: &ThemeQuery, _server_id: &str) -> laravel::Result<Page> {
    let mut owner = visible(user, id).await?;
    let inherit = query.inherit_from_parent();
    loop {
        let base = Item::query().filter(Item::owner_id.eq(owner.id) & Item::extra_type.eq(extra_type) & items::visible(user).await?);
        let themes = items::order_by_sort(base, query.sort_by.as_deref(), query.sort_order.as_deref(), user).order_by(Item::sort_name).get().await?;
        // shortcut: the walk stops below the library, which never owns extras here.
        let parent = match owner.parent_id {
            Some(parent) if inherit && themes.is_empty() => Item::find(parent).await?,
            _ => None,
        };
        let Some(parent) = parent else {
            // Jellyfin's walk ends on the AggregateFolder root when no ancestor has themes.
            let owner_id = if inherit && themes.is_empty() { AGGREGATE_ROOT_ID.to_owned() } else { owner.id.simple().to_string() };
            return Ok(Page { total_record_count: themes.len() as u64, items: themes, start_index: 0, owner_id: Some(owner_id) });
        };
        owner = parent;
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GenreRef {
    name: String,
    id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GenreFilters {
    genres: Vec<GenreRef>,
    tags: Vec<String>,
    years: Vec<i32>,
    official_ratings: Vec<String>,
    audio_languages: Vec<LanguageRef>,
    subtitle_languages: Vec<LanguageRef>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LanguageRef {
    name: String,
    value: String,
}

/// `GET /items/filters2`: genres with their ids, and the audio and subtitle languages of the matching items.
pub async fn filters2(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<GenreFilters>> {
    let user = choice.user(me).await?;
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // shortcut: years and ratings read SQL over the SQL conditions, so an engine-only filter can widen them, until the engine indexes them as facets.
    let mut years: Vec<i32> = matching.clone().filter(Item::year.gt(0)).pluck(Item::year).await?.into_iter().flatten().collect();
    years.sort_unstable();
    years.dedup();
    let mut official_ratings: Vec<String> = matching.clone().filter(Item::official_rating.ne("")).pluck(Item::official_rating).await?.into_iter().flatten().collect();
    official_ratings.sort_unstable();
    official_ratings.dedup();
    let (tags, genres, audio, subtitle) = match engine_facets(&user, &query, &["genres", "tags", "audio_languages", "subtitle_languages"]).await? {
        Some(mut facets) => {
            let tags = browse::distinct_tags(facets.remove("tags").unwrap_or_default().iter().map(String::as_str));
            let genres = Genre::query().filter(Genre::name.is_in(facets.remove("genres").unwrap_or_default())).order_by(Genre::name).get().await?;
            (tags, genres, facets.remove("audio_languages").unwrap_or_default(), facets.remove("subtitle_languages").unwrap_or_default())
        }
        None => {
            let tag_lists: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::tags.is_null()).pluck(Item::tags).await?;
            let tags = browse::distinct_tags(tag_lists.iter().flatten().flat_map(|list| list.iter()).map(String::as_str));
            let audio: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::audio_languages.is_null()).pluck(Item::audio_languages).await?;
            let subtitle: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::subtitle_languages.is_null()).pluck(Item::subtitle_languages).await?;
            let codes = |lists: Vec<Option<LazyJson<Vec<String>>>>| lists.iter().flatten().flat_map(|list| list.iter()).cloned().collect::<Vec<String>>();
            (tags, Genre::query().filter(browse::tagging(matching, &query)).order_by(Genre::name).get().await?, codes(audio), codes(subtitle))
        }
    };
    let genres = genres.into_iter().map(|g| GenreRef { name: g.name, id: g.id.simple().to_string() }).collect();
    // Jellyfin names languages from its ISO 639-2 table in English, only for video types; "und" stands for none.
    let kinds = query.include_item_types.as_deref().unwrap_or("");
    let with_languages = ["Movie", "Series", "Season", "Episode"].iter().any(|k| resources::csv(kinds).iter().any(|t| t == *k));
    let languages = |mut codes: Vec<String>| {
        if !with_languages {
            return Vec::new();
        }
        codes.sort_unstable();
        codes.dedup();
        let mut found: Vec<LanguageRef> = codes.into_iter().map(|code| {
            let name = crate::jellyfin::media_stream::english_name(&code).map_or_else(|| code.clone(), |n| format!("{n} ({code})"));
            LanguageRef { name, value: code }
        }).collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    };
    Ok(Json(GenreFilters { genres, tags, years, official_ratings, audio_languages: languages(audio), subtitle_languages: languages(subtitle) }))
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct UtcTime {
    request_reception_time: String,
    response_transmission_time: String,
}

/// `GET /get_utc_time`
pub async fn utc_time() -> Json<UtcTime> {
    let received = laravel::now().timestamp().to_string();
    let sent = laravel::now().timestamp().to_string();
    Json(UtcTime { request_reception_time: received, response_transmission_time: sent })
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ClientLog {
    file_name: String,
}

/// `POST /client_log/document`: the client's log goes to ours.
pub async fn client_log(Authenticated(user): Authenticated<User>, UseApi(body, _): UseApi<Bytes, media::Text>) -> laravel::Result<Json<ClientLog>> {
    let system = super::dashboard::section("system", laravel::config().section::<crate::config::server::Server>()).await?;
    if system["AllowClientLogUpload"].as_bool() == Some(false) {
        return Err(laravel::abort(403));
    }
    // Jellyfin's `MaxDocumentSize`.
    if body.len() > 1_000_000 {
        return Err(laravel::abort(413));
    }
    let name = format!("upload_{}_{}.log", user.name, laravel::now().timestamp().as_second());
    tracing::info!(file = %name, log = %String::from_utf8_lossy(&body), "client log");
    Ok(Json(ClientLog { file_name: name }))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    position_ticks: Option<i64>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    media_source_id: Option<String>,
    play_method: Option<String>,
    play_session_id: Option<String>,
    live_stream_id: Option<String>,
    #[serde(default)]
    can_seek: bool,
    #[serde(default)]
    is_paused: bool,
    #[serde(default)]
    is_muted: bool,
    volume_level: Option<i32>,
}

impl Playing {
    fn state(self) -> super::dashboard::PlayState {
        let mut state = super::dashboard::PlayState { position_ticks: self.position_ticks, audio_stream_index: self.audio_stream_index, subtitle_stream_index: self.subtitle_stream_index,
            media_source_id: self.media_source_id, play_method: self.play_method, is_paused: self.is_paused, is_muted: self.is_muted,
            volume_level: self.volume_level, can_seek: self.can_seek, ..Default::default() };
        super::playback::valid_method(&mut state, self.play_session_id.as_deref());
        state
    }
}

async fn record(user: &User, id: &str, query: &Playing, event: Event) -> laravel::Result<Item> {
    let item = Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    super::items::may_see(user, &item).await?.then_some(()).or_abort(404)?;
    let position_ms = query.position_ticks.map(resources::ms);
    UserItem::record(user.id, &item, Playback { position_ms, audio_stream_index: query.audio_stream_index, subtitle_stream_index: query.subtitle_stream_index, event, resume: super::playback::resume().await? }).await?;
    Ok(item)
}

/// `POST /playing_items/{id}`: the old protocol, with the report in the query string.
pub async fn playing_start(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Start).await?;
    super::playback::playing(&request, &item, query.state()).await?;
    super::playback::log(&user, &item, &request, false).await?;
    Ok(NoContent)
}

/// `POST /playing_items/{id}/progress`
pub async fn playing_progress(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Progress).await?;
    super::playback::playing(&request, &item, query.state()).await?;
    Ok(NoContent)
}

/// `DELETE /playing_items/{id}`
pub async fn playing_stopped(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Stop).await?;
    if let Some(session) = query.play_session_id.clone() {
        crate::hls::job::stop(&crate::hls::job::Owner { device: None, session: Some(session) }).await;
    }
    if let Some(id) = query.live_stream_id.as_deref().and_then(resources::parse_id) {
        crate::jellyfin::live_tv::hls::stop(id);
    }
    super::playback::forget_playing(&request).await?;
    super::playback::log(&user, &item, &request, true).await?;
    Ok(NoContent)
}

/// `GET /items/{id}/special_features`: the owner's extras shown as special features, by sort name.
pub async fn special_features(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    let user = choice.user(me).await?;
    owned(&user, &id, Item::extra_type.is_in(crate::scan::extras::DISPLAYED), server_id()).await
}

/// `GET /users/{user_id}/items/{id}/special_features`
pub async fn special_features_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    special_features(user, Query(UserChoice::default()), Params(id)).await
}

/// `GET /items/{id}/local_trailers`: the owner's trailer files, by sort name.
pub async fn local_trailers(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    let user = choice.user(me).await?;
    owned(&user, &id, Item::extra_type.eq("Trailer"), server_id()).await
}

/// `GET /users/{user_id}/items/{id}/local_trailers`
pub async fn local_trailers_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    local_trailers(user, Query(UserChoice::default()), Params(id)).await
}

/// The extras of a visible item matching `kind`, with every field as Jellyfin's default options.
async fn owned(user: &User, id: &str, kind: Condition, server_id: &str) -> laravel::Result<Scoped<ItemView, Vec<Item>>> {
    let uid = parse_id(id).or_abort(404)?;
    let extras = async {
        let access = items::visible(user).await?;
        listing::eager(Item::query().filter(Item::owner_id.eq(uid) & kind & access).order_by(Item::sort_name), &Shape::full(), user).get().await
    };
    // Both run at once; visible's 404 wins over an error of the extras query.
    let (owner, extras) = tokio::join!(visible(user, id), extras);
    owner?;
    let mut extras = extras?;
    let view = listing::view(&mut extras, user, server_id, Shape::full()).await?;
    Ok(Scoped(view, extras))
}

/// `GET /user_views/grouping_options`: the user's movie and show libraries, by name.
pub async fn grouping_options(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Vec<NameId>>> {
    let user = choice.user(me).await?;
    let libraries = Library::query().order_by(Library::name).get().await?;
    Ok(Json(
        libraries
            .into_iter()
            .filter(|l| matches!(l.kind.as_str(), "movies" | "tvshows" | "") && items::library_allowed(&user, Some(l.id)))
            .map(|l| NameId { name: l.name, id: l.id.simple().to_string() })
            .collect(),
    ))
}
