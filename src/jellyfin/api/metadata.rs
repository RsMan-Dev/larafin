//! Identification against TheMovieDb: remote search, apply a match, external ids and remote images.
//! Without `TMDB_API_KEY`, Jellyfin's public key is used.

use std::borrow::Cow;
use std::net::IpAddr;
use std::cmp::Reverse;

use laravel::config::Section;
use laravel::db;
use laravel::http::{client, NoContent};
use laravel::prelude::*;
use larafin_json::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

use larafin_settings::Server;
use larafin_settings::Tmdb;
use crate::extensions;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::api::{dashboard, edit, music_providers};
use crate::jellyfin::resources::parse_id;
use crate::models::{Image, Item, LazyJson, Person, Trailer, User};
use crate::policies::AdminPolicy;

const PROVIDER: &str = "TheMovieDb";
const OMDB: &str = "The Open Movie Database";
const AUDIODB: &str = "TheAudioDB";
const IMAGES: &str = "https://image.tmdb.org/t/p/";
/// The image hosts a remote picture may come from; the URL comes from the client.
const HOSTS: [&str; 4] = [IMAGES, "https://www.theaudiodb.com/", "https://r2.theaudiodb.com/", "https://m.media-amazon.com/"];

/// The TMDB collection behind a Jellyfin kind, as `BoxSet` or as the router spells it, `box_set`.
pub(crate) fn path(kind: &str) -> Option<&'static str> {
    match kind.replace('_', "").to_ascii_lowercase().as_str() {
        "movie" | "trailer" => Some("movie"),
        "series" => Some("tv"),
        "boxset" => Some("collection"),
        "person" => Some("person"),
        _ => None,
    }
}

// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn fetch(tmdb: &Tmdb, path: &str, query: &[(&str, String)]) -> laravel::Result<Value> {
    let key = tmdb.key.as_str();
    let mut request = client::get(format!("{}/{path}", tmdb.url.trim_end_matches('/'))).query(query);
    // A v4 read token is a JWT; a v3 key goes in the query string.
    request = if key.starts_with("eyJ") { request.token(key) } else { request.query([("api_key", key)]) };
    let response = request.await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(if response.status() == 404 { 404 } else { 502 }));
    }
    response.json::<Value>().map_err(|_| laravel::abort(502))
}

/// The image part of TMDB's configuration, as Jellyfin's TMDb plugin serves it.
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all(serialize = "PascalCase"))]
#[schemars(rename_all = "PascalCase")]
pub struct ImageConfig {
    base_url: String,
    secure_base_url: String,
    backdrop_sizes: Vec<String>,
    logo_sizes: Vec<String>,
    poster_sizes: Vec<String>,
    profile_sizes: Vec<String>,
    still_sizes: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ClientConfig {
    images: ImageConfig,
}

pub async fn client_configuration(Authenticated(_): Authenticated<User>, tmdb: Section<Tmdb>) -> laravel::Result<Json<ImageConfig>> {
    let config: ClientConfig = serde_json::from_value(fetch(&tmdb, "configuration", &[]).await?).map_err(|_| laravel::abort(502))?;
    Ok(Json(config.images))
}

pub(crate) async fn language(server: &Server) -> laravel::Result<String> {
    let system = dashboard::section("system", server).await?;
    Ok(system["PreferredMetadataLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").to_owned())
}

/// The language of a library's metadata, else the server's.
pub(crate) async fn library_language(options: Option<&Value>, server: &Server) -> laravel::Result<String> {
    match options.and_then(|o| o["PreferredMetadataLanguage"].as_str()).filter(|l| !l.is_empty()) {
        Some(language) => Ok(language.to_owned()),
        None => language(server).await,
    }
}

// Value: a TMDB response read field by field, most of them optional.
pub(crate) fn image(file: &Value, size: &str) -> Option<String> {
    file.as_str().map(|f| format!("{IMAGES}{size}{f}"))
}

pub(crate) fn year(date: &Value) -> Option<i32> {
    date.as_str()?.get(..4)?.parse().ok()
}

async fn by_id(id: &str) -> laravel::Result<Item> {
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

async fn visible_by_id(id: &str, user: &User) -> laravel::Result<Item> {
    crate::jellyfin::api::access::find_visible(parse_id(id).or_abort(404)?, user).await?.or_abort(404)
}

/// The item's own value when `keep` and it has one (a local NFO wins), else the provider's.
fn kept<T>(keep: bool, own: Option<T>, found: Option<T>) -> Option<T> {
    if keep { own.or(found) } else { found }
}

/// TMDB's alternative titles then its translated titles, in TMDB's order, without blanks nor the key of `name` or `original_title`.
fn alternative_titles(found: &Value, name: &str, original_title: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::from([Item::search_key(name)]);
    seen.extend(original_title.map(Item::search_key));
    let alternative = &found["alternative_titles"];
    let listed = alternative["titles"].as_array().or_else(|| alternative["results"].as_array());
    let translated = found["translations"]["translations"].as_array();
    listed.into_iter().flatten().filter_map(|t| t["title"].as_str())
        .chain(translated.into_iter().flatten().filter_map(|t| t["data"]["title"].as_str().or(t["data"]["name"].as_str())))
        .filter(|t| {
            let key = Item::search_key(t);
            !key.is_empty() && seen.insert(key)
        })
        .map(str::to_owned)
        .collect()
}

/// A TMDB match's details, cast and images written to the item; shared by `apply`, the refresh and the scan jobs.
/// With `keep` (a local NFO file), the item's own values win and its name is kept.
// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn apply_details(item: &mut Item, tmdb: &Tmdb, path: &str, tmdb_id: &str, language: String, replace_images: bool, keep: bool) -> laravel::Result<()> {
    let rules = crate::models::current_sort_rules().await?;
    let lang2: String = language.chars().take(2).collect();
    let query = [("language", language), ("append_to_response", "external_ids,credits,videos,alternative_titles,translations".into()), ("include_video_language", format!("{lang2},en,null"))];
    let found = fetch(tmdb, &format!("{path}/{tmdb_id}"), &query).await?;
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let mut ids = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    ids.insert("Tmdb".into(), tmdb_id.into());
    if let Some(imdb) = found["external_ids"]["imdb_id"].as_str().or(found["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        ids.insert("Imdb".into(), imdb.into());
    }
    let name = if keep || item.locked("Name") { item.name.clone() } else { found.get("title").or(found.get("name")).and_then(Value::as_str).unwrap_or(&item.name).to_owned() };
    let studios: Vec<String> = found.get("production_companies").or(found.get("networks")).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect();
    let studios = if item.locked("Studios") || (keep && item.studios.as_ref().is_some_and(|s| !s.is_empty())) { item.studios.clone() } else { Some(LazyJson::from(studios)) };
    let runtime = if item.locked("Runtime") { item.runtime_seconds } else { item.runtime_seconds.or(found["runtime"].as_i64().map(|m| m as i32 * 60)) };
    let sort_name = if keep || item.locked("Name") { item.sort_name.clone() } else { rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number) };
    let original_title = kept(keep, item.original_title.clone(), found.get("original_title").or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned));
    let original_language = kept(keep, item.original_language.clone(), found["original_language"].as_str().filter(|l| !l.is_empty()).map(str::to_owned));
    let overview = if item.locked("Overview") { item.overview.clone() } else { kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned)) };
    let tagline = kept(keep, item.tagline.clone(), found["tagline"].as_str().filter(|t| !t.is_empty()).map(str::to_owned));
    let release_year = kept(keep, item.year, year(&date));
    let premiere = kept(keep, item.premiere_date, premiere);
    let rating = kept(keep, item.community_rating, found["vote_average"].as_f64().filter(|r| *r > 0.0));
    let videos: &[Value] = found["videos"]["results"].as_array().map_or(&[], Vec::as_slice);
    let youtube = |kind: &str| -> Vec<Trailer> {
        videos.iter().filter(|v| v["site"] == "YouTube" && v["type"] == kind).filter_map(|v| Some(Trailer { url: format!("https://www.youtube.com/watch?v={}", v["key"].as_str()?), name: v["name"].as_str().map(str::to_owned), language: v["iso_639_1"].as_str().map(str::to_owned) })).collect()
    };
    let mut found_trailers = youtube("Trailer");
    if found_trailers.is_empty() {
        found_trailers = youtube("Teaser");
    }
    let has_trailers = item.remote_trailers.as_ref().is_some_and(|t| !t.is_empty());
    let remote_trailers = if item.locked("RemoteTrailers") || (keep && has_trailers) || found_trailers.is_empty() { item.remote_trailers.clone() } else { Some(LazyJson::from(found_trailers)) };
    let titles = alternative_titles(&found, &name, original_title.as_deref());
    let alternative = if item.locked("Name") { item.alternative_titles.clone() } else { kept(keep, item.alternative_titles.clone().filter(|t| !t.is_empty()), Some(LazyJson::from(titles))) };
    item.update()
        .remote_trailers(remote_trailers)
        .alternative_titles(alternative)
        .sort_name(sort_name)
        .name(name)
        .original_title(original_title)
        .original_language(original_language)
        .overview(overview)
        .tagline(tagline)
        .year(release_year)
        .premiere_date(premiere)
        .community_rating(rating)
        .runtime_seconds(runtime)
        .studios(studios)
        .provider_ids(Some(LazyJson::from(ids.clone())))
        .await?;
    let genres: Vec<String> = found["genres"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(str::to_owned)).collect();
    if !item.locked("Genres") && (!keep || !db::table("genre_item").filter(db::col("item_id").eq(item.id)).exists().await?) {
        edit::sync_genres(item, &genres).await?;
    }
    if !item.locked("Cast") && (!keep || !db::table("item_person").filter(db::col("item_id").eq(item.id)).exists().await?) {
        people(item, &found, replace_images).await?;
    }
    for (kind, file) in [("Primary", &found["poster_path"]), ("Backdrop", &found["backdrop_path"])] {
        if let (Some(url), true) = (image(file, "original").as_deref(), replace_images || !item.has_picture(kind)) {
            download_into(item, kind, url).await?;
        }
    }
    Ok(())
}

/// A season's overview, air date and poster from its series' TMDB id; its name stays.
// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn season_details(item: &mut Item, tmdb: &Tmdb, series_tmdb_id: &str, language: String, keep: bool) -> laravel::Result<()> {
    let Some(number) = item.index_number else { return Ok(()) };
    let found = fetch(tmdb, &format!("tv/{series_tmdb_id}/season/{number}"), &[("language", language)]).await?;
    let date = &found["air_date"];
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let overview = if item.locked("Overview") { item.overview.clone() } else { kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned)) };
    let (premiere, release_year) = (kept(keep, item.premiere_date, premiere), kept(keep, item.year, year(date)));
    item.update().overview(overview).premiere_date(premiere).year(release_year).await?;
    if let (Some(url), false) = (image(&found["poster_path"], "original"), item.has_picture("Primary")) {
        download_into(item, "Primary", &url).await?;
    }
    Ok(())
}

/// An episode's name, overview, air date, rating, TMDB id and still from its series' TMDB id.
// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn episode_details(item: &mut Item, tmdb: &Tmdb, series_tmdb_id: &str, language: String, keep: bool) -> laravel::Result<()> {
    let rules = crate::models::current_sort_rules().await?;
    let (Some(season), Some(number)) = (item.parent_index_number, item.index_number) else { return Ok(()) };
    let found = fetch(tmdb, &format!("tv/{series_tmdb_id}/season/{season}/episode/{number}"), &[("language", language)]).await?;
    let date = &found["air_date"];
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let name = match found["name"].as_str().filter(|n| !n.is_empty()) {
        Some(name) if !keep && !item.locked("Name") => name.to_owned(),
        _ => item.name.clone(),
    };
    let sort_name = if keep || item.locked("Name") { item.sort_name.clone() } else { rules.key_of("Episode", &name, item.parent_index_number, item.index_number) };
    let overview = kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned));
    let mut ids = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    if let Some(id) = found["id"].as_i64() {
        ids.insert("Tmdb".into(), id.to_string());
    }
    let (premiere, release_year) = (kept(keep, item.premiere_date, premiere), kept(keep, item.year, year(date)));
    let rating = kept(keep, item.community_rating, found["vote_average"].as_f64().filter(|r| *r > 0.0));
    item.update()
        .name(name)
        .sort_name(sort_name)
        .overview(overview)
        .premiere_date(premiere)
        .year(release_year)
        .community_rating(rating)
        .provider_ids(Some(LazyJson::from(ids.clone())))
        .await?;
    if let (Some(url), false) = (image(&found["still_path"], "original"), item.has_picture("Primary")) {
        download_into(item, "Primary", &url).await?;
    }
    Ok(())
}

/// Cast (30 first, by billing order) and the crew jobs we keep; they replace the item's people.
// Value: a TMDB response read field by field, most of them optional.
async fn people(item: &Item, found: &Value, replace_images: bool) -> laravel::Result<()> {
    let mut cast: Vec<&Value> = found["credits"]["cast"].as_array().into_iter().flatten().collect();
    cast.sort_by_key(|c| c["order"].as_i64().unwrap_or(i64::MAX));
    let mut credits: Vec<(&Value, &'static str, Option<&str>)> = cast.into_iter().take(30).map(|c| (c, "Actor", c["character"].as_str())).collect();
    credits.extend(found["credits"]["crew"].as_array().into_iter().flatten().filter_map(|c| Some((c, crew_kind(c["job"].as_str()?)?, None))));
    // One query for the known names, then the missing people are created once each.
    let mut names: Vec<String> = credits.iter().filter_map(|(c, _, _)| c["name"].as_str().filter(|n| !n.is_empty()).map(str::to_owned)).collect();
    names.sort_unstable();
    names.dedup();
    let mut known: HashMap<String, Person> = Person::query().filter(Person::name.is_in(&names)).get().await?.into_iter().map(|p| (p.name.clone(), p)).collect();
    let missing: Vec<String> = names.iter().filter(|n| !known.contains_key(*n)).cloned().collect();
    // The id hashes the lowercased name: a person known under another case already holds it.
    let rows: Vec<db::Values> = missing.iter().map(|name| db::values! { id: name_id("Person", name), name: name.clone(), sort_name: name.to_ascii_lowercase(), search_name: crate::models::Item::search_key(name) }).collect();
    if !rows.is_empty() {
        db::table("people").insert_or_ignore(rows).await?;
    }
    let created: HashMap<laravel::str::Uuid, Person> = Person::query().filter(Person::id.is_in(missing.iter().map(|n| name_id("Person", n)).collect::<Vec<_>>())).get().await?.into_iter().map(|p| (p.id, p)).collect();
    laravel::search::sync(&created.values().cloned().collect::<Vec<_>>()).await?;
    known.extend(missing.iter().filter_map(|n| Some((n.clone(), created.get(&name_id("Person", n))?.clone()))));
    let mut rows = Vec::new();
    for (position, (credit, kind, role)) in credits.into_iter().enumerate() {
        let Some(name) = credit["name"].as_str().filter(|n| !n.is_empty()) else { continue };
        let Some(person) = known.get_mut(name) else { continue };
        let has = person.images.as_ref().is_some_and(|l| !l.is_empty());
        if let (Some(url), true) = (image(&credit["profile_path"], "original").as_deref(), replace_images || !has) {
            // A photo that cannot be downloaded or read leaves the person without one; the log says why.
            match fetch_image(url, "Primary", &person.id.simple().to_string()).await {
                Ok(entry) => person.update().images(Some(db::Json(vec![entry]))).await?,
                Err(e) => tracing::warn!(person = name, error = ?e, "TMDB person photo skipped"),
            }
        }
        rows.push(db::values! { item_id: item.id, person_id: person.id, kind: kind, role: role.map(str::to_owned), position: position as i32 });
    }
    // Join row without a model: delete all the item's rows, then insert several per person, which sync/attach cannot do.
    db::table("item_person").filter(db::col("item_id").eq(item.id)).delete().await?;
    if !rows.is_empty() {
        db::table("item_person").insert(rows).await?;
    }
    laravel::search::sync(item).await?;
    Ok(())
}

/// A TMDB photo for a person who has none, by its TMDB id or else the first name match; false when TMDB has none.
pub(crate) async fn person_photo(person: &mut Person, tmdb: &Tmdb) -> laravel::Result<bool> {
    let found = match person.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty()) {
        Some(id) => fetch(tmdb, &format!("person/{id}"), &[]).await?,
        None => fetch(tmdb, "search/person", &[("query", person.name.clone())]).await?["results"][0].clone(),
    };
    let Some(url) = image(&found["profile_path"], "original") else { return Ok(false) };
    let entry = fetch_image(&url, "Primary", &person.id.simple().to_string()).await?;
    person.update().images(Some(db::Json(vec![entry]))).await?;
    Ok(true)
}

/// Jellyfin's on-demand refresh of a person's detail: TMDB's biography and photo while the person has neither,
/// at most every 3 days; nothing without a TMDB key. The date is kept even when TMDB has no match.
pub(crate) async fn refresh_person(person: &mut Person, tmdb: &Tmdb) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let complete = person.overview.as_deref().is_some_and(|o| !o.trim().is_empty()) && person.images.is_some();
    let stale = person.date_last_refreshed.is_none_or(|at| now.as_second() - at.as_second() > 3 * 86_400);
    if tmdb.key.is_empty() || complete || !stale {
        return Ok(());
    }
    let id = match person.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty()) {
        Some(id) => Some(id.clone()),
        None => fetch(tmdb, "search/person", &[("query", person.name.clone())]).await?["results"][0]["id"].as_u64().map(|id| id.to_string()),
    };
    let biography = match id {
        Some(id) => fetch(tmdb, &format!("person/{id}"), &[]).await?["biography"].as_str().filter(|b| !b.trim().is_empty()).map(str::to_owned),
        None => None,
    };
    person.update().overview(biography).date_last_refreshed(Some(now)).await?;
    if person.images.is_none() {
        person_photo(person, tmdb).await?;
    }
    Ok(())
}

/// The Jellyfin kind of a TMDB crew job; the other jobs are not imported.
fn crew_kind(job: &str) -> Option<&'static str> {
    Some(match job {
        "Director" => "Director",
        "Writer" | "Screenplay" => "Writer",
        "Producer" => "Producer",
        "Composer" => "Composer",
        _ => return None,
    })
}

async fn download_into(item: &mut Item, kind: &str, url: &str) -> laravel::Result<()> {
    let entry = fetch_image(url, kind, &item.id.simple().to_string()).await?;
    store_picture(item, entry).await
}

/// Saves a provider's picture in place of the one of its kind; a frame of the video it replaces is deleted with its file.
async fn store_picture(item: &mut Item, entry: Image) -> laravel::Result<()> {
    let frames: Vec<Image> = item.images.as_deref().into_iter().flatten().filter(|i| i.kind == entry.kind && item.is_frame(i)).cloned().collect();
    edit::add_image(item, entry).await?;
    for frame in &frames {
        super::images::forget(frame).await?;
    }
    Ok(())
}

/// An extension's picture: any https URL to a public host, with the same limits as the providers' pictures.
pub(crate) async fn download_from_extension(item: &mut Item, kind: &str, url: &str) -> laravel::Result<()> {
    if !public_https(url) {
        return Err(laravel::abort(400));
    }
    let entry = fetch_bytes(url, kind, &item.id.simple().to_string()).await?;
    store_picture(item, entry).await
}

/// https to a public name or address: no `localhost`, `.local`, single-label or private, loopback, link-local IPv4 address.
fn public_https(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains(['@', '[']) || url.contains("..") {
        return false;
    }
    let host = authority.rsplit_once(':').map_or(authority, |(host, _)| host);
    if !host.contains('.') || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast()),
        Ok(IpAddr::V6(_)) => false,
        Err(_) => true,
    }
}

/// Stores a remote picture under `name`; only the providers' image hosts are trusted, the URL comes from the client.
async fn fetch_image(url: &str, kind: &str, name: &str) -> laravel::Result<Image> {
    if !HOSTS.iter().any(|host| url.starts_with(host)) || url.contains("..") {
        return Err(laravel::abort(400));
    }
    fetch_bytes(url, kind, name).await
}

async fn fetch_bytes(url: &str, kind: &str, name: &str) -> laravel::Result<Image> {
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    super::images::store_bytes(response.bytes().to_vec(), kind, name).await
}

/// `GET /items/{id}/external_id_infos`
pub async fn external_ids(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<ExternalIdInfo>>> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(infos(&by_id(&id).await?.kind)))
}

/// One external id a client may look up: its provider name, key and the item type it applies to.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalIdInfo {
    name: Cow<'static, str>,
    key: Cow<'static, str>,
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
}

/// The external ids Jellyfin offers per kind of item, in its order; a kind without any gets none.
pub(crate) fn infos(kind: &str) -> Vec<ExternalIdInfo> {
    let list: &[(&str, &str, Option<&str>)] = match kind {
        "Movie" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Movie")), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "Trailer" => &[("IMDb", "Imdb", None), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "MusicVideo" => &[("IMDb", "Imdb", None), ("IMVDb", "IMVDb", None), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "Series" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Series")), ("Zap2It", "Zap2It", None)],
        "Season" => &[("TheMovieDb", "Tmdb", Some("Season"))],
        "Episode" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Episode"))],
        "Person" => &[("Comic Vine", "ComicVine", Some("Person")), ("IMDb", "Imdb", Some("Person")), ("TheMovieDb", "Tmdb", Some("Person"))],
        "MusicArtist" => &[("MusicBrainz", "MusicBrainzArtist", Some("Artist")), ("TheAudioDB", "AudioDbArtist", Some("Artist"))],
        "MusicAlbum" => &[
            ("MusicBrainz", "MusicBrainzAlbum", Some("Album")),
            ("MusicBrainz", "MusicBrainzArtist", Some("OtherArtist")),
            ("MusicBrainz", "MusicBrainzReleaseGroup", Some("ReleaseGroup")),
            ("TheAudioDB", "AudioDbAlbum", None),
            ("TheAudioDB", "AudioDbArtist", Some("OtherArtist")),
        ],
        "Audio" => &[
            ("MusicBrainz", "MusicBrainzAlbumArtist", Some("AlbumArtist")),
            ("MusicBrainz", "MusicBrainzAlbum", Some("Album")),
            ("MusicBrainz", "MusicBrainzArtist", Some("OtherArtist")),
            ("MusicBrainz", "MusicBrainzRecording", Some("Recording")),
            ("MusicBrainz", "MusicBrainzReleaseGroup", Some("ReleaseGroup")),
            ("MusicBrainz", "MusicBrainzTrack", Some("Track")),
            ("TheAudioDB", "AudioDbAlbum", Some("Album")),
            ("TheAudioDB", "AudioDbArtist", Some("OtherArtist")),
        ],
        "Book" => &[("Comic Vine", "ComicVine", None), ("Google Books", "GoogleBooks", None), ("ISBN", "ISBN", None)],
        _ => &[],
    };
    let mut infos: Vec<ExternalIdInfo> = list.iter().map(|&(name, key, applies)| ExternalIdInfo { name: name.into(), key: key.into(), kind: applies }).collect();
    let declared = extensions::external_ids().into_iter().filter(|s| s.types.is_empty() || s.types.iter().any(|t| t == kind));
    infos.extend(declared.map(|s| ExternalIdInfo { name: s.name.into(), key: s.key.into(), kind: None }));
    infos
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteImageQuery {
    r#type: Option<String>,
    #[serde(default)]
    start_index: usize,
    limit: Option<usize>,
    provider_name: Option<String>,
    #[serde(default)]
    include_all_languages: bool,
}

/// `GET /items/{id}/remote_images`: the pictures of the item's providers, filtered, sorted and paged.
pub async fn images(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<RemoteImageQuery>, tmdb: Section<Tmdb>, server: Section<Server>) -> laravel::Result<Json<RemoteImages>> {
    let item = visible_by_id(&id, &user).await?;
    let preferred = language(&server).await?;
    let kind = q.r#type.as_deref();
    let providers = provider_list(&item.kind);
    let mut list = Vec::new();
    for provider in providers.iter().filter(|p| supports(p, kind) && q.provider_name.as_deref().is_none_or(|n| n.eq_ignore_ascii_case(p.name))) {
        match provider_images(provider.name, &item, &tmdb, &preferred).await {
            Ok(found) => list.extend(found),
            Err(e) => tracing::warn!(provider = provider.name, error = ?e, "remote images skipped"),
        }
    }
    let all = q.include_all_languages;
    list.retain(|i| {
        let language = i.language.as_deref().unwrap_or_default();
        kind.is_none_or(|t| i.kind == t) && (all || language.is_empty() || language.eq_ignore_ascii_case(&preferred) || language.eq_ignore_ascii_case("en"))
    });
    list.sort_by_key(|i| {
        let rating = (i.community_rating.unwrap_or(0.0) * 10.0).round() as i64;
        (Reverse(language_rank(i.language.as_deref().unwrap_or_default(), &preferred)), Reverse(rating), Reverse(i.vote_count.unwrap_or(0)))
    });
    let total = list.len();
    let images = list.into_iter().skip(q.start_index).take(q.limit.unwrap_or(usize::MAX)).collect();
    let providers = providers.iter().filter(|p| supports(p, kind)).map(|p| p.name).collect();
    Ok(Json(RemoteImages { images, total_record_count: total, providers }))
}

fn supports(provider: &Provider, kind: Option<&str>) -> bool {
    kind.is_none_or(|t| provider.supported_images.contains(&t))
}

/// Sorts a picture in the metadata language first, then English, then the ones without language.
fn language_rank(language: &str, preferred: &str) -> u8 {
    if language.eq_ignore_ascii_case(preferred) {
        4
    } else if language.eq_ignore_ascii_case("en") {
        3
    } else if language.is_empty() {
        2
    } else {
        0
    }
}

/// The pictures one provider has for the item; a provider that fails is logged by the caller and gives none.
async fn provider_images(name: &str, item: &Item, tmdb: &Tmdb, preferred: &str) -> laravel::Result<Vec<RemoteImage>> {
    match name {
        PROVIDER => tmdb_images(item, tmdb, preferred).await,
        OMDB => omdb_images(item).await,
        _ => audiodb_images(item).await,
    }
}

/// TMDb's pictures of a movie, trailer, series, collection or person; seasons and episodes have none here.
async fn tmdb_images(item: &Item, tmdb: &Tmdb, preferred: &str) -> laravel::Result<Vec<RemoteImage>> {
    let Some(path) = path(&item.kind) else { return Ok(vec![]) };
    let Some(id) = tmdb_id_of(tmdb, path, item.provider_ids.as_deref()).await?.filter(|i| i.chars().all(|c| c.is_ascii_digit())) else { return Ok(vec![]) };
    let found = fetch(tmdb, &format!("{path}/{id}/images"), &[]).await?;
    let mut list = Vec::new();
    for (field, origin) in [("posters", "Primary"), ("backdrops", "Backdrop"), ("logos", "Logo"), ("stills", "Primary"), ("profiles", "Primary")] {
        for i in found[field].as_array().into_iter().flatten() {
            let language = image_language(i["iso_639_1"].as_str().unwrap_or_default(), i["iso_3166_1"].as_str().unwrap_or_default(), preferred);
            let kind = if origin == "Backdrop" && !language.is_empty() { "Thumb" } else { origin };
            let size = if origin == "Backdrop" { "w780" } else { "w500" };
            list.push(RemoteImage { thumbnail_url: image(&i["file_path"], size), height: i["height"].as_i64(), width: i["width"].as_i64(), community_rating: i["vote_average"].as_f64(),
                vote_count: i["vote_count"].as_i64(), language: Some(language), ..RemoteImage::new(PROVIDER, image(&i["file_path"], "original"), kind) });
        }
    }
    Ok(list)
}

/// Jellyfin's TMDb image language: the image's own, or the request's when the image has the request's region or language.
fn image_language(lang: &str, region: &str, request: &str) -> String {
    if lang.is_empty() || lang.eq_ignore_ascii_case("xx") {
        return String::new();
    }
    let parts: Vec<&str> = request.split('-').collect();
    if parts.len() != 2 || !parts[0].eq_ignore_ascii_case(lang) {
        return lang.to_owned();
    }
    let wanted = parts[1];
    let same_region = if wanted == "419" { !region.eq_ignore_ascii_case("ES") } else { wanted.eq_ignore_ascii_case("CH") || region.eq_ignore_ascii_case(wanted) };
    if region.is_empty() || same_region { request.to_owned() } else { format!("{lang}-{}", region.to_ascii_uppercase()) }
}

/// The TMDb id of an item: its own, else the movie its IMDb id finds.
pub(crate) async fn tmdb_id_of(tmdb: &Tmdb, path: &str, ids: Option<&BTreeMap<String, String>>) -> laravel::Result<Option<String>> {
    if let Some(id) = ids.and_then(|p| p.get("Tmdb")) {
        return Ok(Some(id.clone()));
    }
    let Some(imdb) = ids.and_then(|p| p.get("Imdb")).filter(|_| path == "movie") else { return Ok(None) };
    let found = fetch(tmdb, &format!("find/{imdb}"), &[("external_source", "imdb_id".into())]).await?;
    Ok(found["movie_results"][0]["id"].as_i64().map(|i| i.to_string()))
}

/// The Open Movie Database poster of the item's IMDb id, when it has one.
async fn omdb_images(item: &Item) -> laravel::Result<Vec<RemoteImage>> {
    let Some(imdb) = item.provider_ids.as_deref().and_then(|p| p.get("Imdb")).filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric())) else { return Ok(vec![]) };
    let response = client::get(format!("https://www.omdbapi.com?apikey=2c9d9507&plot=full&r=json&i={imdb}")).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    let found = response.json::<Value>().map_err(|_| laravel::abort(502))?;
    Ok(found["Poster"].as_str().filter(|p| !p.is_empty() && *p != "N/A").map(|p| RemoteImage::new(OMDB, Some(p.to_owned()), "Primary")).into_iter().collect())
}

/// TheAudioDB's pictures of a music artist or album, from its MusicBrainz id.
async fn audiodb_images(item: &Item) -> laravel::Result<Vec<RemoteImage>> {
    let ids = item.provider_ids.as_deref().cloned().unwrap_or_default();
    Ok(music_providers::images(&item.kind, &ids).await?.into_iter().map(|(kind, url)| RemoteImage::new(AUDIODB, Some(url), kind)).collect())
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteImages {
    images: Vec<RemoteImage>,
    total_record_count: usize,
    providers: Vec<&'static str>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteImage {
    provider_name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    community_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vote_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(rename = "Type")]
    kind: &'static str,
    rating_type: &'static str,
}

impl RemoteImage {
    /// A picture with no size, language or vote: the providers' own fields are set on top of it.
    fn new(provider_name: &'static str, url: Option<String>, kind: &'static str) -> Self {
        Self { provider_name, url, thumbnail_url: None, height: None, width: None, community_rating: None, vote_count: None, language: None, kind, rating_type: "Score" }
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    r#type: String,
    image_url: String,
}

/// `POST /items/{id}/remote_images/download?type=&imageUrl=`
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Download>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = by_id(&id).await?;
    if !["Primary", "Backdrop", "Logo", "Thumb", "Banner", "Art", "Disc"].contains(&q.r#type.as_str()) {
        return Err(laravel::abort(400));
    }
    download_into(&mut item, &q.r#type, &q.image_url).await?;
    Ok(NoContent)
}

/// `GET /items/{id}/remote_images/providers`: the providers of the item's kind, configured or not.
pub async fn providers(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<Provider>>> {
    Ok(Json(provider_list(&visible_by_id(&id, &user).await?.kind)))
}

/// The providers Jellyfin has for each kind of item, with the image types each one supports.
fn provider_list(kind: &str) -> Vec<Provider> {
    let list: &[(&str, &[&str])] = match kind {
        "Movie" | "Trailer" => &[(PROVIDER, &["Primary", "Backdrop", "Logo", "Thumb"]), (OMDB, &["Primary"])],
        "Series" => &[(PROVIDER, &["Primary", "Backdrop", "Logo", "Thumb"])],
        "Season" | "Person" => &[(PROVIDER, &["Primary"])],
        "Episode" => &[(PROVIDER, &["Primary"]), (OMDB, &["Primary"])],
        "BoxSet" => &[(PROVIDER, &["Primary", "Backdrop", "Thumb"])],
        "MusicArtist" => &[(AUDIODB, &["Primary", "Logo", "Banner", "Backdrop"])],
        "MusicAlbum" => &[(AUDIODB, &["Primary", "Disc"])],
        _ => &[],
    };
    list.iter().map(|&(name, supported_images)| Provider { name, supported_images }).collect()
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Provider {
    name: &'static str,
    supported_images: &'static [&'static str],
}

#[cfg(test)]
mod tests {
    use super::public_https;

    #[test]
    fn extension_pictures_come_from_public_https_hosts_only() {
        assert!(public_https("https://s4.anilist.co/file/a.jpg"));
        assert!(public_https("https://assets.fanart.tv/fanart/x.jpg?v=1"));
        assert!(public_https("https://example.com:8443/a.jpg"));
        for url in ["http://s4.anilist.co/a.jpg", "https://localhost/a.jpg", "https://intranet/a.jpg", "https://127.0.0.1/a.jpg", "https://10.0.0.5/a.jpg", "https://169.254.1.1/a.jpg", "https://[::1]/a.jpg", "https://u@example.com/a.jpg", "https://a.local/a.jpg", "https://example.com/../a.jpg"] {
            assert!(!public_https(url), "{url}");
        }
    }
}
