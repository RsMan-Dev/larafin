//! Identification against TheMovieDb: remote search, apply a match, remote images.
//! Without `TMDB_API_KEY` every search is empty, as Jellyfin with its provider disabled.

use laravel::config::Section;
use laravel::db;
use laravel::http::client;
use laravel::model::row;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::api::{dashboard, edit};
use crate::jellyfin::resources::parse_id;
use crate::models::{Image, Item, Person, User};
use crate::policies::AdminPolicy;

const PROVIDER: &str = "TheMovieDb";
const IMAGES: &str = "https://image.tmdb.org/t/p/";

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
async fn fetch(tmdb: &Tmdb, path: &str, query: &[(&str, String)]) -> laravel::Result<Value> {
    let key = tmdb.key.as_deref().or_abort(404)?;
    let mut request = client::get(format!("{}/{path}", tmdb.url.trim_end_matches('/'))).query(query);
    // A v4 read token is a JWT; a v3 key goes in the query string.
    request = if key.starts_with("eyJ") { request.token(key) } else { request.query([("api_key", key)]) };
    let response = request.await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(if response.status() == 404 { 404 } else { 502 }));
    }
    response.json::<Value>().map_err(|_| laravel::abort(502))
}

pub(crate) async fn language(server: &Server) -> laravel::Result<String> {
    let system = dashboard::section("system", server).await?;
    Ok(system["PreferredMetadataLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").to_owned())
}

// Value: a TMDB response read field by field, most of them optional.
fn image(file: &Value, size: &str) -> Option<String> {
    file.as_str().map(|f| format!("{IMAGES}{size}{f}"))
}

fn year(date: &Value) -> Option<i32> {
    date.as_str()?.get(..4)?.parse().ok()
}

/// A TMDB match as the remote search lists it.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteResult {
    name: Option<String>,
    provider_ids: BTreeMap<&'static str, String>,
    production_year: Option<i32>,
    premiere_date: Option<String>,
    image_url: Option<String>,
    search_provider_name: &'static str,
    overview: Option<String>,
}

// Value: a TMDB response read field by field, most of them optional.
fn result(found: &Value) -> RemoteResult {
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let picture = found.get("poster_path").or(found.get("profile_path")).unwrap_or(&Value::Null);
    RemoteResult {
        name: found.get("title").or(found.get("name")).and_then(Value::as_str).map(str::to_owned),
        provider_ids: BTreeMap::from([("Tmdb", found["id"].to_string())]),
        production_year: year(&date),
        premiere_date: date.as_str().filter(|d| !d.is_empty()).map(str::to_owned),
        image_url: image(picture, "w500"),
        search_provider_name: PROVIDER,
        overview: found["overview"].as_str().map(str::to_owned),
    }
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct ProviderIds {
    tmdb: Option<String>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
#[derive(Default)]
pub struct SearchInfo {
    metadata_language: Option<String>,
    provider_ids: Option<ProviderIds>,
    name: Option<String>,
    year: Option<i64>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct RemoteSearch {
    search_info: Option<SearchInfo>,
}

/// `POST /items/remote_search/{kind}`: by TMDB id when the query carries one, else by name and year.
pub async fn search(Authenticated(user): Authenticated<User>, Params(kind): Params<String>, tmdb: Section<Tmdb>, server: Section<Server>, request: Request) -> laravel::Result<Json<Vec<RemoteResult>>> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let (Some(path), Some(_)) = (path(&kind), tmdb.key.as_ref()) else { return Ok(Json(vec![])) };
    let body: RemoteSearch = request.parse()?;
    let info = body.search_info.unwrap_or_default();
    let language = info.metadata_language.unwrap_or(language(&server).await?);
    if let Some(id) = info.provider_ids.and_then(|p| p.tmdb).filter(|i| i.chars().all(|c| c.is_ascii_digit()) && !i.is_empty()) {
        let found = fetch(&tmdb, &format!("{path}/{id}"), &[("language", language)]).await?;
        return Ok(Json(vec![result(&found)]));
    }
    let name = info.name.unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Ok(Json(vec![]));
    }
    let mut query = vec![("query", name), ("language", language)];
    if let Some(y) = info.year {
        query.push((if path == "tv" { "first_air_date_year" } else { "year" }, y.to_string()));
    }
    let found = fetch(&tmdb, &format!("search/{path}"), &query).await?;
    Ok(Json(found["results"].as_array().into_iter().flatten().map(result).collect()))
}

async fn tmdb_item(user: &User, id: &str) -> laravel::Result<(Item, &'static str)> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    let path = path(&item.kind).filter(|p| *p != "person").or_abort(400)?;
    Ok((item, path))
}

#[laravel::query]
pub struct ApplyOptions {
    replace_all_images: Option<bool>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct RemoteApply {
    provider_ids: Option<ProviderIds>,
}

/// `POST /items/remote_search/apply/{id}`: the chosen match's details replace the item's metadata.
pub async fn apply(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<ApplyOptions>, tmdb: Section<Tmdb>, server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    let (mut item, path) = tmdb_item(&user, &id).await?;
    let chosen: RemoteApply = request.parse()?;
    let tmdb_id = chosen.provider_ids.and_then(|p| p.tmdb).filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).or_abort(400)?;
    let language = language(&server).await?;
    apply_details(&mut item, &tmdb, path, &tmdb_id, language, options.replace_all_images.unwrap_or(false)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A TMDB match's details, cast and images written to the item; shared by `apply` and the refresh job.
// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn apply_details(item: &mut Item, tmdb: &Tmdb, path: &str, tmdb_id: &str, language: String, replace_images: bool) -> laravel::Result<()> {
    let found = fetch(tmdb, &format!("{path}/{tmdb_id}"), &[("language", language), ("append_to_response", "external_ids,credits".into())]).await?;
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let mut ids = item.provider_ids.clone().map(|ids| ids.0).unwrap_or_default();
    ids.insert("Tmdb".into(), tmdb_id.into());
    if let Some(imdb) = found["external_ids"]["imdb_id"].as_str().or(found["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        ids.insert("Imdb".into(), imdb.into());
    }
    let name = found.get("title").or(found.get("name")).and_then(Value::as_str).unwrap_or(&item.name).to_owned();
    let studios: Vec<String> = found.get("production_companies").or(found.get("networks")).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect();
    let runtime = item.runtime_seconds.or(found["runtime"].as_i64().map(|m| m as i32 * 60));
    let sort_name = Item::sort_key_of(&item.kind, &name, item.parent_index_number, item.index_number);
    item.update()
        .sort_name(sort_name)
        .name(name)
        .original_title(found.get("original_title").or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned))
        .original_language(found["original_language"].as_str().filter(|l| !l.is_empty()).map(str::to_owned))
        .overview(found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned))
        .tagline(found["tagline"].as_str().filter(|t| !t.is_empty()).map(str::to_owned))
        .year(year(&date))
        .premiere_date(premiere)
        .community_rating(found["vote_average"].as_f64().filter(|r| *r > 0.0))
        .runtime_seconds(runtime)
        .studios(Some(db::Json(studios)))
        .provider_ids(Some(db::Json(ids)))
        .await?;
    let genres: Vec<String> = found["genres"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(str::to_owned)).collect();
    edit::sync_genres(item, &genres).await?;
    people(item, &found, replace_images).await?;
    for (kind, file) in [("Primary", &found["poster_path"]), ("Backdrop", &found["backdrop_path"])] {
        let has = item.images.as_ref().is_some_and(|l| l.iter().any(|i| i.kind == kind));
        if let (Some(url), true) = (image(file, "original").as_deref(), replace_images || !has) {
            download_into(item, kind, url).await?;
        }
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
    Person::insert(missing.iter().map(|name| row!(Person { id: name_id("Person", name), name: name.clone(), sort_name: name.to_ascii_lowercase(), search_name: crate::models::Item::search_key(name) }))).await?;
    let created = Person::query().filter(Person::name.is_in(&missing)).get().await?;
    laravel::search::sync(&created).await?;
    known.extend(created.into_iter().map(|p| (p.name.clone(), p)));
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
    edit::add_image(item, entry).await
}

/// Stores a TMDB image under `name`; only TMDB's image host is trusted, the URL comes from the client.
async fn fetch_image(url: &str, kind: &str, name: &str) -> laravel::Result<Image> {
    if !url.starts_with(IMAGES) || url.contains("..") {
        return Err(laravel::abort(400));
    }
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    super::images::store_bytes(response.bytes().to_vec(), kind, name).await
}

/// `GET /items/{id}/external_id_infos`
pub async fn external_ids(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<ExternalIdInfo>>> {
    let (item, _) = tmdb_item(&user, &id).await?;
    Ok(Json(infos(&item.kind)))
}

/// One external id a client may look up: its provider name, key and the kind of item.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalIdInfo {
    name: &'static str,
    key: &'static str,
    #[serde(rename = "Type")]
    kind: String,
}

pub(crate) fn infos(kind: &str) -> Vec<ExternalIdInfo> {
    let mut out = vec![ExternalIdInfo { name: PROVIDER, key: "Tmdb", kind: kind.to_owned() }];
    if kind != "BoxSet" {
        out.push(ExternalIdInfo { name: "IMDb", key: "Imdb", kind: kind.to_owned() });
    }
    out
}

#[laravel::query]
pub struct ImageQuery {
    r#type: Option<String>,
    start_index: Option<usize>,
    limit: Option<usize>,
}

/// `GET /items/{id}/remote_images`: posters, backdrops and logos TMDB holds for the item's match.
pub async fn images(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<ImageQuery>, tmdb: Section<Tmdb>) -> laravel::Result<Json<RemoteImages>> {
    let (item, path) = tmdb_item(&user, &id).await?;
    let tmdb_id = item.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| i.chars().all(|c| c.is_ascii_digit()));
    let (Some(tmdb_id), Some(_)) = (tmdb_id, tmdb.key.as_ref()) else {
        return Ok(Json(RemoteImages { images: vec![], total_record_count: 0, providers: vec![] }));
    };
    let found = fetch(&tmdb, &format!("{path}/{tmdb_id}/images"), &[]).await?;
    let mut list = Vec::new();
    for (field, kind) in [("posters", "Primary"), ("backdrops", "Backdrop"), ("logos", "Logo")] {
        if q.r#type.as_deref().is_some_and(|t| t != kind) {
            continue;
        }
        for i in found[field].as_array().into_iter().flatten() {
            list.push(RemoteImage { provider_name: PROVIDER, url: image(&i["file_path"], "original"), thumbnail_url: image(&i["file_path"], "w300"),
                width: i["width"].as_i64(), height: i["height"].as_i64(), community_rating: i["vote_average"].as_f64(), vote_count: i["vote_count"].as_i64(),
                language: i["iso_639_1"].as_str().map(str::to_owned), kind, rating_type: "Score" });
        }
    }
    let total = list.len();
    let images = list.into_iter().skip(q.start_index.unwrap_or(0)).take(q.limit.unwrap_or(usize::MAX)).collect();
    Ok(Json(RemoteImages { images, total_record_count: total, providers: vec![PROVIDER] }))
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteImages {
    images: Vec<RemoteImage>,
    total_record_count: usize,
    providers: Vec<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteImage {
    provider_name: &'static str,
    url: Option<String>,
    thumbnail_url: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
    community_rating: Option<f64>,
    vote_count: Option<i64>,
    language: Option<String>,
    #[serde(rename = "Type")]
    kind: &'static str,
    rating_type: &'static str,
}

#[laravel::query]
pub struct Download {
    r#type: String,
    image_url: String,
}

/// `POST /items/{id}/remote_images/download?type=&imageUrl=`
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Download>) -> laravel::Result<StatusCode> {
    let (mut item, _) = tmdb_item(&user, &id).await?;
    if !["Primary", "Backdrop", "Logo", "Thumb", "Banner", "Art", "Disc"].contains(&q.r#type.as_str()) {
        return Err(laravel::abort(400));
    }
    download_into(&mut item, &q.r#type, &q.image_url).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /items/{id}/remote_images/providers`
pub async fn providers(tmdb: Section<Tmdb>) -> Json<Vec<Provider>> {
    let list = if tmdb.key.is_some() { vec![Provider { name: PROVIDER, supported_images: &["Primary", "Backdrop", "Logo"] }] } else { vec![] };
    Json(list)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Provider {
    name: &'static str,
    supported_images: &'static [&'static str],
}

