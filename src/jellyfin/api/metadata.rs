//! Identification against TheMovieDb: remote search, apply a match, remote images.
//! Without `TMDB_API_KEY` every search is empty, as Jellyfin with its provider disabled.

use laravel::config::Section;
use laravel::http::client;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::jellyfin::api::{dashboard, edit};
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, User};
use crate::policies::AdminPolicy;

const PROVIDER: &str = "TheMovieDb";
const IMAGES: &str = "https://image.tmdb.org/t/p/";

/// The TMDB collection behind a Jellyfin kind, as `BoxSet` or as the router spells it, `box_set`.
fn path(kind: &str) -> Option<&'static str> {
    match kind.replace('_', "").to_ascii_lowercase().as_str() {
        "movie" | "trailer" => Some("movie"),
        "series" => Some("tv"),
        "boxset" => Some("collection"),
        "person" => Some("person"),
        _ => None,
    }
}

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

async fn language(server: &Server) -> laravel::Result<String> {
    let system = dashboard::section("system", server).await?;
    Ok(system["PreferredMetadataLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").to_owned())
}

fn image(file: &Value, size: &str) -> Value {
    file.as_str().map_or(Value::Null, |f| json!(format!("{IMAGES}{size}{f}")))
}

fn year(date: &Value) -> Option<i32> {
    date.as_str()?.get(..4)?.parse().ok()
}

fn result(found: &Value) -> Value {
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let name = found.get("title").or(found.get("name")).cloned().unwrap_or(Value::Null);
    let picture = found.get("poster_path").or(found.get("profile_path")).unwrap_or(&Value::Null);
    json!({ "name": name, "provider_ids": { "Tmdb": found["id"].to_string() }, "production_year": year(&date),
        "premiere_date": date.as_str().filter(|d| !d.is_empty()), "image_url": image(picture, "w500"),
        "search_provider_name": PROVIDER, "overview": found["overview"] })
}

/// `POST /items/remote_search/{kind}`: by TMDB id when the query carries one, else by name and year.
pub async fn search(Authenticated(user): Authenticated<User>, Params(kind): Params<String>, tmdb: Section<Tmdb>, server: Section<Server>, request: Request) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let (Some(path), Some(_)) = (path(&kind), tmdb.key.as_ref()) else { return Ok(Json(Pascal(vec![]))) };
    let body: Value = request.parse()?;
    let info = &body["SearchInfo"];
    let language = info["MetadataLanguage"].as_str().map_or(language(&server).await?, str::to_owned);
    if let Some(id) = info["ProviderIds"]["Tmdb"].as_str().filter(|i| i.chars().all(|c| c.is_ascii_digit()) && !i.is_empty()) {
        let found = fetch(&tmdb, &format!("{path}/{id}"), &[("language", language)]).await?;
        return Ok(Json(Pascal(vec![result(&found)])));
    }
    let name = info["Name"].as_str().unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Ok(Json(Pascal(vec![])));
    }
    let mut query = vec![("query", name), ("language", language)];
    if let Some(y) = info["Year"].as_i64() {
        query.push((if path == "tv" { "first_air_date_year" } else { "year" }, y.to_string()));
    }
    let found = fetch(&tmdb, &format!("search/{path}"), &query).await?;
    Ok(Json(Pascal(found["results"].as_array().into_iter().flatten().map(result).collect())))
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

/// `POST /items/remote_search/apply/{id}`: the chosen match's details replace the item's metadata.
/// shortcut: cast and crew are not imported, until people get their own TMDB lookup.
pub async fn apply(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<ApplyOptions>, tmdb: Section<Tmdb>, server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    let (mut item, path) = tmdb_item(&user, &id).await?;
    let chosen: Value = request.parse()?;
    let tmdb_id = chosen["ProviderIds"]["Tmdb"].as_str().filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).or_abort(400)?;
    let language = language(&server).await?;
    let found = fetch(&tmdb, &format!("{path}/{tmdb_id}"), &[("language", language), ("append_to_response", "external_ids".into())]).await?;
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let mut ids = item.provider_ids.clone().filter(Value::is_object).unwrap_or_else(|| json!({}));
    ids["Tmdb"] = json!(tmdb_id);
    if let Some(imdb) = found["external_ids"]["imdb_id"].as_str().or(found["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        ids["Imdb"] = json!(imdb);
    }
    let name = found.get("title").or(found.get("name")).and_then(Value::as_str).unwrap_or(&item.name).to_owned();
    let studios: Vec<&Value> = found.get("production_companies").or(found.get("networks")).and_then(Value::as_array).into_iter().flatten().map(|c| &c["name"]).collect();
    let runtime = item.runtime_seconds.or(found["runtime"].as_i64().map(|m| m as i32 * 60));
    item.update()
        .sort_name(name.to_lowercase())
        .name(name)
        .original_title(found.get("original_title").or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned))
        .overview(found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned))
        .tagline(found["tagline"].as_str().filter(|t| !t.is_empty()).map(str::to_owned))
        .year(year(&date))
        .premiere_date(premiere)
        .community_rating(found["vote_average"].as_f64().filter(|r| *r > 0.0))
        .runtime_seconds(runtime)
        .studios(Some(json!(studios)))
        .provider_ids(Some(ids))
        .await?;
    let genres: Vec<String> = found["genres"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(str::to_owned)).collect();
    edit::sync_genres(&item, &genres).await?;
    let replace = options.replace_all_images.unwrap_or(false);
    for (kind, file) in [("Primary", &found["poster_path"]), ("Backdrop", &found["backdrop_path"])] {
        let has = item.images.as_ref().and_then(Value::as_array).is_some_and(|l| l.iter().any(|i| i["type"] == kind));
        if let (Some(url), true) = (image(file, "original").as_str(), replace || !has) {
            download_into(&mut item, kind, url).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn download_into(item: &mut Item, kind: &str, url: &str) -> laravel::Result<()> {
    // Only TMDB's image host: the URL comes from the client.
    if !url.starts_with(IMAGES) || url.contains("..") {
        return Err(laravel::abort(400));
    }
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    let entry = super::images::store_bytes(response.bytes().to_vec(), kind, &item.id.simple().to_string()).await?;
    edit::add_image(item, entry).await
}

/// `GET /items/{id}/external_id_infos`
pub async fn external_ids(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    let (item, _) = tmdb_item(&user, &id).await?;
    Ok(Json(Pascal(infos(&item.kind))))
}

pub(crate) fn infos(kind: &str) -> Vec<Value> {
    let mut out = vec![json!({ "name": PROVIDER, "key": "Tmdb", "type": kind })];
    if kind != "BoxSet" {
        out.push(json!({ "name": "IMDb", "key": "Imdb", "type": kind }));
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
pub async fn images(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<ImageQuery>, tmdb: Section<Tmdb>) -> laravel::Result<Json<Pascal<Value>>> {
    let (item, path) = tmdb_item(&user, &id).await?;
    let tmdb_id = item.provider_ids.as_ref().and_then(|p| p["Tmdb"].as_str()).filter(|i| i.chars().all(|c| c.is_ascii_digit()));
    let (Some(tmdb_id), Some(_)) = (tmdb_id, tmdb.key.as_ref()) else {
        return Ok(Json(Pascal(json!({ "images": [], "total_record_count": 0, "providers": [] }))));
    };
    let found = fetch(&tmdb, &format!("{path}/{tmdb_id}/images"), &[]).await?;
    let mut list = Vec::new();
    for (field, kind) in [("posters", "Primary"), ("backdrops", "Backdrop"), ("logos", "Logo")] {
        if q.r#type.as_deref().is_some_and(|t| t != kind) {
            continue;
        }
        for i in found[field].as_array().into_iter().flatten() {
            list.push(json!({ "provider_name": PROVIDER, "url": image(&i["file_path"], "original"), "thumbnail_url": image(&i["file_path"], "w300"),
                "width": i["width"], "height": i["height"], "community_rating": i["vote_average"], "vote_count": i["vote_count"],
                "language": i["iso_639_1"], "type": kind, "rating_type": "Score" }));
        }
    }
    let total = list.len();
    let page: Vec<Value> = list.into_iter().skip(q.start_index.unwrap_or(0)).take(q.limit.unwrap_or(usize::MAX)).collect();
    Ok(Json(Pascal(json!({ "images": page, "total_record_count": total, "providers": [PROVIDER] }))))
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
pub async fn providers(tmdb: Section<Tmdb>) -> Json<Pascal<Value>> {
    let list = if tmdb.key.is_some() { json!([{ "name": PROVIDER, "supported_images": ["Primary", "Backdrop", "Logo"] }]) } else { json!([]) };
    Json(Pascal(list))
}

/// `GET /tmdb/client_configuration`: TMDB's image sizes, fixed for years.
pub async fn client_configuration() -> Json<Pascal<Value>> {
    Json(Pascal(json!({ "base_url": "http://image.tmdb.org/t/p/", "secure_base_url": IMAGES,
        "backdrop_sizes": ["w300", "w780", "w1280", "original"], "logo_sizes": ["w45", "w92", "w154", "w185", "w300", "w500", "original"],
        "poster_sizes": ["w92", "w154", "w185", "w342", "w500", "w780", "original"], "profile_sizes": ["w45", "w185", "h632", "original"],
        "still_sizes": ["w92", "w185", "w300", "original"] })))
}
