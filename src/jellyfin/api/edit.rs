//! The metadata editor of jellyfin-web: an admin edits one item.

use crate::jellyfin::local_metadata;
use crate::jellyfin::media;
use larafin_openapi::UseApi;
use laravel::validation::Valid;
use std::collections::BTreeMap;

use laravel::axum::body::Bytes;
use laravel::config::Section;
use laravel::model::{joined, row};
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use larafin_settings::Server;
use crate::jellyfin::api::images;
use crate::jellyfin::api::localization;
use larafin_localization::{Country, Culture, ParentalRating};
use crate::jellyfin::resources::parse_id;
use crate::jellyfin::name_id::name_id;
use larafin_configuration::NameValuePair;
use crate::models::{Genre, Image, Item, ItemGenre, LazyJson, Library, User};
use crate::policies::AdminPolicy;

/// The fields of the client's item the editor can change; the client sends the whole item back.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct ItemInput {
    name: Option<String>,
    forced_sort_name: Option<String>,
    original_title: Option<String>,
    original_language: Option<String>,
    overview: Option<String>,
    #[serde(default)]
    taglines: Vec<String>,
    production_year: Option<i32>,
    premiere_date: Option<String>,
    end_date: Option<String>,
    status: Option<String>,
    index_number: Option<i32>,
    parent_index_number: Option<i32>,
    display_order: Option<String>,
    community_rating: Option<f64>,
    critic_rating: Option<f64>,
    official_rating: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    studios: Vec<larafin_configuration::NameGuidPair>,
    provider_ids: Option<BTreeMap<String, String>>,
    lock_data: Option<bool>,
    locked_fields: Option<Vec<String>>,
    people: Option<Vec<PersonInput>>,
}

/// A person of the editor's list: Jellyfin's `UpdatePeople` keeps only the name, role and kind.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PersonInput {
    name: Option<String>,
    role: Option<String>,
    r#type: Option<String>,
}

/// Jellyfin's `PersonKind` names; another value is `Unknown`, as its enum parsing leaves it.
const PERSON_KINDS: [&str; 25] = [
    "Unknown", "Actor", "Director", "Composer", "Writer", "GuestStar", "Producer", "Conductor", "Lyricist", "Arranger", "Engineer", "Mixer",
    "Remixer", "Creator", "Artist", "AlbumArtist", "Author", "Illustrator", "Penciller", "Inker", "Colorist", "Letterer", "CoverArtist", "Editor", "Translator",
];

fn date(text: Option<&str>) -> Option<Date> {
    text?.get(..10)?.parse().ok()
}

fn blank(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

/// `POST /items/{id}`: a `People` list replaces the item's people, as Jellyfin's `UpdatePeople` does.
pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Valid(input): Valid<ItemInput>) -> laravel::Result<NoContent> {
    let rules = crate::models::current_sort_rules().await?;
    let mut item = editable(&user, &id).await?;
    let name = blank(input.name).unwrap_or_else(|| item.name.clone());
    let sort_name = blank(input.forced_sort_name).map_or_else(|| rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number), |forced| rules.key(&forced));
    let studios: Vec<String> = input.studios.into_iter().filter_map(|s| s.name).collect();
    let lock_data = input.lock_data.unwrap_or(false);
    let locked_fields = match input.locked_fields {
        Some(fields) => Some(LazyJson::from(fields.into_iter().filter(|f| Item::LOCKABLE.contains(&f.as_str())).collect::<Vec<String>>())),
        None => item.locked_fields.clone(),
    };
    let lock_changed = lock_data != item.lock_data;
    let display_order = blank(input.display_order);
    // As Jellyfin: a series whose display order changes is refreshed in full, with its metadata replaced.
    let order_changed = item.kind == "Series" && display_order != item.display_order;
    item.update()
        .name(name)
        .sort_name(sort_name)
        .original_title(blank(input.original_title))
        .original_language(blank(input.original_language))
        .overview(blank(input.overview))
        .tagline(input.taglines.into_iter().next())
        .year(input.production_year)
        .premiere_date(date(input.premiere_date.as_deref()))
        .end_date(date(input.end_date.as_deref()))
        .status(input.status.filter(|s| matches!(s.as_str(), "Continuing" | "Ended" | "Unreleased")))
        .index_number(input.index_number)
        .parent_index_number(input.parent_index_number)
        .display_order(display_order)
        .community_rating(input.community_rating)
        .critic_rating(input.critic_rating)
        .official_rating(blank(input.official_rating))
        .tags(Some(LazyJson::from(input.tags)))
        .studios(Some(LazyJson::from(studios)))
        .provider_ids(input.provider_ids.map(LazyJson::from))
        .lock_data(lock_data)
        .locked_fields(locked_fields)
        .await?;
    if lock_changed {
        // A lock on an item reaches the children, as Jellyfin's editor does.
        let children = descendants(vec![item.id]).await?;
        if !children.is_empty() {
            Item::query().filter(Item::id.is_in(children)).update().lock_data(lock_data).await?;
        }
    }
    if order_changed {
        crate::jobs::RefreshItem { item_id: item.id, replace_all_metadata: true, replace_all_images: false, full_refresh: true, regenerate_trickplay: false, alone: false }.dispatch().on_queue("high").await?;
    }
    sync_genres(&item, &input.genres).await?;
    if let Some(people) = input.people {
        let people: Vec<(String, &'static str, Option<String>)> = people
            .into_iter()
            .filter_map(|p| {
                let kind = PERSON_KINDS.iter().find(|k| p.r#type.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(k))).copied().unwrap_or("Unknown");
                Some((blank(p.name)?.trim().to_owned(), kind, blank(p.role)))
            })
            .collect();
        item.people().sync(Vec::<crate::models::Person>::new()).await?;
        crate::scan::attach_people(&item, &people).await?;
    }
    if matches!(item.kind.as_str(), "Season" | "Episode") {
        crate::jellyfin::episode_order::rebuild(Item::id.eq(item.id)).await?;
    }
    local_metadata::save(item.id).await;
    Ok(NoContent)
}

/// The items under `roots`, children and grandchildren alike, each once.
pub(crate) async fn descendants(roots: Vec<Uuid>) -> laravel::Result<Vec<Uuid>> {
    let mut seen: std::collections::HashSet<Uuid> = roots.iter().copied().collect();
    let mut frontier = roots;
    let mut all = Vec::new();
    while !frontier.is_empty() {
        let children: Vec<Uuid> = Item::query().filter(Item::series_id.is_in(&frontier) | Item::parent_id.is_in(&frontier)).pluck(Item::id).await?;
        frontier = children.into_iter().filter(|c| seen.insert(*c)).collect();
        all.extend(frontier.iter().copied());
    }
    Ok(all)
}

pub(crate) async fn sync_genres(item: &Item, names: &[String]) -> laravel::Result<()> {
    let mut names: Vec<String> = names.iter().map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()).collect();
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.to_lowercase()));
    let known: Vec<String> = Genre::query().filter(Genre::name.is_in(&names)).pluck(Genre::name).await?;
    let missing: Vec<String> = names.iter().filter(|n| !known.contains(n)).cloned().collect();
    Genre::insert(missing.iter().map(|name| row!(Genre { id: name_id("Genre", name), name: name.clone() }))).await?;
    // A bulk insert fires no model event: an external search engine learns of the new genres here.
    if !missing.is_empty() {
        laravel::search::sync(Genre::query().filter(Genre::name.is_in(&missing))).await?;
    }
    let ids: std::collections::HashMap<String, Uuid> = Genre::query().filter(Genre::name.is_in(&names)).get().await?.into_iter().map(|g| (g.name, g.id)).collect();
    let ids: Vec<_> = names.iter().enumerate().filter_map(|(i, n)| Some((*ids.get(n)?, joined!(ItemGenre { position: i as i32 })))).collect();
    item.genres().sync(ids).await?;
    // A relation write fires no model event, so the item's document is synced here.
    laravel::search::sync(item).await
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct EditorOptions {
    parental_rating_options: &'static Vec<ParentalRating>,
    countries: &'static Vec<Country>,
    cultures: &'static Vec<Culture>,
    external_id_infos: Vec<super::metadata::ExternalIdInfo>,
    content_type: Option<String>,
    content_type_options: Vec<NameValuePair>,
}

/// `GET /items/{id}/metadata_editor`
pub async fn editor(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<EditorOptions>> {
    let item = editable(&user, &id).await?;
    let (parental_rating_options, countries, cultures) = localization::lists().await?;
    // As Jellyfin: the type of the item's folder, and the options, when nothing is inherited or the folder has its own type.
    let stored = stored_types(&server).await?;
    let folder = containing_folder(&item);
    let configured = folder.as_ref().and_then(|f| stored.0.get(f).cloned().flatten());
    let inherited = match item.library_id {
        Some(library) => Library::find(library).await?.map(|l| l.kind).filter(|k| k != "mixed"),
        None => None,
    }.or_else(|| folder.as_deref().and_then(|f| ancestors(f).filter_map(|p| stored.0.get(p).cloned().flatten()).last()));
    let offered = inherited.is_none() || configured.is_some();
    Ok(Json(EditorOptions { parental_rating_options, countries, cultures, external_id_infos: super::metadata::infos(&item.kind),
        content_type: configured.filter(|_| offered), content_type_options: if offered { content_type_options(inherited.as_deref()) } else { Vec::new() } }))
}


const KINDS: [&str; 7] = ["Primary", "Backdrop", "Banner", "Logo", "Thumb", "Art", "Disc"];

fn images(item: &Item) -> Vec<Image> {
    item.images.as_deref().cloned().unwrap_or_default()
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ImageInfo {
    image_type: String,
    image_index: i32,
    image_tag: String,
    width: Option<i64>,
    height: Option<i64>,
    blur_hash: Option<String>,
    size: u64,
}

/// `GET /items/{id}/images`
pub async fn image_index(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<ImageInfo>>> {
    let item = super::extras::visible(&user, &id).await?;
    let mut seen = std::collections::HashMap::new();
    let list = images(&item);
    let mut infos = Vec::with_capacity(list.len());
    for i in &list {
        let index = seen.entry(i.kind.clone()).or_insert(-1);
        *index += 1;
        // Jellyfin reports the file's length; a missing file counts as 0 rather than failing the list.
        let size = match laravel::storage::disk(&i.disk) {
            Ok(disk) => disk.size(&i.path).await.unwrap_or(0),
            Err(_) => 0,
        };
        infos.push(ImageInfo { image_type: i.kind.clone(), image_index: *index, image_tag: Image::cache_tag(i), width: i.width, height: i.height, blur_hash: i.blurhash.clone(), size });
    }
    Ok(Json(infos))
}

/// `POST /items/{id}/images/{kind}`: the body is the picture in base64, as jellyfin-web sends it.
/// It replaces the image of that kind, except backdrops, which pile up.
pub async fn image_store(Authenticated(user): Authenticated<User>, Params((id, kind)): Params<(String, String)>, UseApi(body, _): UseApi<Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(laravel::abort(400));
    }
    let mut item = editable(&user, &id).await?;
    let entry = images::store(&body, &kind, &item.id.simple().to_string()).await?;
    add_image(&mut item, entry).await?;
    Ok(NoContent)
}

/// A backdrop is one more; any other kind replaces the image of that kind.
pub(crate) async fn add_image(item: &mut Item, entry: Image) -> laravel::Result<()> {
    let mut list = images(item);
    if entry.kind != "Backdrop" {
        list.retain(|i| i.kind != entry.kind);
    }
    list.push(entry);
    item.update().images(Some(LazyJson::from(list))).await?;
    local_metadata::save(item.id).await;
    Ok(())
}

/// `POST /items/{id}/images/{kind}/{index}`: replaces the `index`th image of that kind, or adds it, as Jellyfin's `SetImage`.
pub async fn image_store_at(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, usize)>, UseApi(body, _): UseApi<Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(laravel::abort(400));
    }
    let mut item = editable(&user, &id).await?;
    let entry = images::store(&body, &kind, &item.id.simple().to_string()).await?;
    let mut list = images(&item);
    match list.iter().enumerate().filter(|(_, i)| i.kind == kind.as_str()).nth(index).map(|(at, _)| at) {
        Some(at) => list[at] = entry,
        None => list.push(entry),
    }
    item.update().images(Some(LazyJson::from(list))).await?;
    local_metadata::save(item.id).await;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewIndex {
    new_index: usize,
}

/// `POST /items/{id}/images/{kind}/{index}/index?new_index=`: moves one image among those of its kind.
pub async fn image_move(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, usize)>, Query(to): Query<NewIndex>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let (mut same, other): (Vec<Image>, Vec<Image>) = images(&item).into_iter().partition(|i| i.kind == kind.as_str());
    (index < same.len() && to.new_index < same.len()).then_some(()).or_abort(400)?;
    let moved = same.remove(index);
    same.insert(to.new_index, moved);
    item.update().images(Some(LazyJson::from(other.into_iter().chain(same).collect::<Vec<_>>()))).await?;
    local_metadata::save(item.id).await;
    Ok(NoContent)
}

/// `DELETE /items/{id}/images/{kind}/{index?}`: forgets the image; an uploaded file goes with it.
pub async fn image_destroy(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, Option<usize>)>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let mut list = images(&item);
    let at = list.iter().enumerate().filter(|(_, i)| i.kind == kind.as_str()).nth(index.unwrap_or(0)).map(|(at, _)| at).or_abort(404)?;
    let removed = list.remove(at);
    images::forget(&removed).await?;
    item.update().images(Some(LazyJson::from(list))).await?;
    local_metadata::remove(item.id, &removed).await;
    local_metadata::save(item.id).await;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContentType {
    content_type: Option<String>,
}

/// The `contenttypes` section: the content type of each containing folder, as Jellyfin's `ContentTypes`.
#[derive(Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(transparent)]
struct ContentTypes(BTreeMap<String, Option<String>>);

/// Entries keyed by item id (before folders) move to the item's containing folder, unless it has its own.
async fn stored_types(server: &Section<Server>) -> laravel::Result<ContentTypes> {
    let mut stored: ContentTypes = serde_json::from_value(super::dashboard::section("contenttypes", server).await?)?;
    let by_id: Vec<(String, Uuid)> = stored.0.keys().filter_map(|k| Uuid::parse_str(k).ok().map(|id| (k.clone(), id))).collect();
    for (key, id) in by_id {
        let value = stored.0.remove(&key).flatten();
        if let (Some(item), Some(value)) = (Item::find(id).await?, value)
            && let Some(folder) = containing_folder(&item)
        {
            stored.0.entry(folder).or_insert(Some(value));
        }
    }
    Ok(stored)
}

/// The folders above `folder`, nearest first, as Jellyfin's item parents.
fn ancestors(folder: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(folder.rsplit_once('/').map(|(p, _)| p), |p| p.rsplit_once('/').map(|(q, _)| q))
}

/// Jellyfin's `ContainingFolderPath`: a folder is its own, a file's is its parent.
fn containing_folder(item: &Item) -> Option<String> {
    let path = item.path.as_deref()?.trim_end_matches('/');
    Some(if !item.leaf() { path.to_owned() } else { path.rsplit_once('/').map_or(String::new(), |(dir, _)| dir.to_owned()) })
}

/// `POST /items/{id}/content_type?contentType=`: kept by containing folder, as Jellyfin; an empty type clears it.
pub async fn content_type(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<ContentType>, server: Section<Server>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let Some(folder) = containing_folder(&item) else { return Ok(NoContent) };
    let mut stored = stored_types(&server).await?;
    match q.content_type.filter(|t| !t.trim().is_empty()) {
        Some(content_type) => stored.0.insert(folder, Some(content_type)),
        None => stored.0.remove(&folder),
    };
    super::dashboard::save("contenttypes", &serde_json::to_value(&stored)?).await?;
    Ok(NoContent)
}

/// As Jellyfin's `GetContentTypeOptions`; a movie or show level (or none inherited) offers only those.
fn content_type_options(inherited: Option<&str>) -> Vec<NameValuePair> {
    const ALL: [(&str, &str); 7] = [("Movies", "movies"), ("Music", "music"), ("Shows", "tvshows"), ("Books", "books"), ("HomeVideos", "homevideos"), ("MusicVideos", "musicvideos"), ("Photos", "photos")];
    let restricted = matches!(inherited, None | Some("movies") | Some("tvshows"));
    std::iter::once(("Inherit", "")).chain(ALL)
        .filter(|(_, value)| !restricted || value.is_empty() || matches!(*value, "movies" | "tvshows"))
        .map(|(name, value)| NameValuePair { name: Some(name.into()), value: Some(value.into()) })
        .collect()
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefreshOptions {
    #[serde(default)]
    replace_all_metadata: bool,
    #[serde(default)]
    replace_all_images: bool,
    #[serde(default)]
    metadata_refresh_mode: String,
    #[serde(default)]
    image_refresh_mode: String,
    #[serde(default)]
    regenerate_trickplay: bool,
}

/// Dispatches the refresh of an item, then of each item below it with the same options.
async fn refresh_tree(job: crate::jobs::RefreshItem) -> laravel::Result<()> {
    let id = job.item_id;
    let below = Item::query().filter(Item::id.ne(id) & (Item::parent_id.eq(id) | Item::series_id.eq(id) | Item::primary_version_id.eq(id))).pluck(Item::id).await?;
    for item_id in std::iter::once(id).chain(below) {
        crate::jobs::RefreshItem { item_id, ..job }.dispatch().on_queue("high").await?;
    }
    Ok(())
}

/// `POST /items/{id}/refresh`: the files are probed again in the queue, and with `ReplaceAllMetadata` TMDB too.
pub async fn refresh(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<RefreshOptions>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let id = item.id;
    // As Jellyfin's `Folder.ValidateChildren`, each item below is refreshed with the same options, in its own job.
    let job = crate::jobs::RefreshItem { item_id: id, replace_all_metadata: options.replace_all_metadata, replace_all_images: options.replace_all_images, full_refresh: options.metadata_refresh_mode == "FullRefresh" || options.image_refresh_mode == "FullRefresh", regenerate_trickplay: options.regenerate_trickplay, alone: true };
    // Boxed: a sync queue runs the jobs inside this future, which would weigh on the route's stack.
    Box::pin(refresh_tree(job)).await?;
    Ok(NoContent)
}
