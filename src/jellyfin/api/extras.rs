//! Small Jellyfin routes: years, ancestors, downloads, the legacy playing reports, the clock and client logs.

use laravel::axum::body::Bytes;
use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::browse::Paging;
use crate::jellyfin::api::items::{ItemQuery, conditions};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, parse_id};
use crate::models::{Activity, Item, Library, Playback, User, UserItem};

fn year_json(year: i32, server_id: &str) -> Value {
    json!({ "name": year.to_string(), "id": crate::jellyfin::auth::hash(&format!("year:{year}"))[..32].to_owned(), "server_id": server_id,
        "type": "Year", "production_year": year, "is_folder": true, "image_tags": {}, "location_type": "FileSystem" })
}

/// `GET /years`: the distinct years of the matching items, newest first.
pub async fn years(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let years: Vec<i32> = matching.filter(!Item::year.is_null()).distinct().order_by(Item::year.desc()).pluck(Item::year).await?.into_iter().flatten().collect();
    let start = page.start_index.unwrap_or(0) as usize;
    let items = years.iter().skip(start).take(page.limit.map_or(usize::MAX, |l| l as usize)).map(|y| year_json(*y, &server.id)).collect();
    Ok(Json(Pascal(Page { items, total_record_count: years.len() as u64, start_index: start as u64 })))
}

/// `GET /years/{year}`
pub async fn year(_: Authenticated<User>, Params(year): Params<i32>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    Item::query().filter(Item::year.eq(year)).exists().await?.then_some(()).or_abort(404)?;
    Ok(Json(Pascal(year_json(year, &server.id))))
}

/// `GET /items/suggestions`: unplayed matching items, at random.
pub async fn suggestions(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let played = UserItem::query().filter(UserItem::user_id.eq(user.id) & UserItem::played.eq(true)).select_column(UserItem::item_id);
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let items = matching.filter(Item::kind.is_in(["Movie", "Series"]) & Item::id.is_not_in(played)).order_by(laravel::db::random()).limit(page.limit.unwrap_or(12)).get().await?;
    let total_record_count = items.len() as u64;
    Ok(Json(Pascal(Page { items: listing::resources(&items, &user, &server.id).await?, total_record_count, start_index: 0 })))
}

/// `GET /items/root`: the user's root folder, parent of the library views.
pub async fn root(_: Authenticated<User>, server: Section<Server>) -> Json<Pascal<Value>> {
    Json(Pascal(json!({ "name": "Media Folders", "id": crate::jellyfin::auth::hash("root")[..32].to_owned(), "server_id": server.id,
        "type": "UserRootFolder", "is_folder": true, "image_tags": {}, "location_type": "FileSystem", "child_count": Library::query().count().await.unwrap_or(0) })))
}

/// `GET /items/{id}/ancestors`: parents up to the library, nearest first.
pub async fn ancestors(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    let mut item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let mut parents = Vec::new();
    while let Some(parent) = item.parent_id.or(item.series_id.filter(|s| *s != item.id && item.kind == "Season")) {
        let Some(found) = Item::find(parent).await? else { break };
        parents.push(found.clone());
        item = found;
    }
    let mut out = listing::resources(&parents, &user, &server.id).await?;
    if let Some(library) = item.library_id.map(Library::find) {
        if let Some(library) = library.await? {
            out.push(json!({ "name": library.name, "id": library.id.simple().to_string(), "server_id": server.id, "type": "CollectionFolder",
                "collection_type": library.kind, "is_folder": true, "image_tags": {}, "location_type": "FileSystem" }));
        }
    }
    Ok(Json(Pascal(out)))
}

/// `GET /items/{id}/download`: the file itself, if the user's policy allows downloads.
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    if resources::policy(&user)["enable_content_downloading"] == false {
        return Err(laravel::abort(403));
    }
    file(Authenticated(user), Params(id)).await
}

/// `GET /items/{id}/file`
pub async fn file(_: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?.stream()
}

/// `GET /items/{id}/theme_songs` and `theme_videos`: none.
pub async fn themes(Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    let owner_id = parse_id(&id).or_abort(404)?.simple().to_string();
    Ok(Json(Pascal(json!({ "items": [], "total_record_count": 0, "start_index": 0, "owner_id": owner_id }))))
}

/// `GET /items/filters2`: genres with their ids.
pub async fn filters2(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Pascal<Value>>> {
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c)).select_column(Item::id);
    let linked = laravel::db::table("genre_item").select(["genre_id"]).filter(laravel::db::col("item_id").is_in(matching));
    let genres = crate::models::Genre::query().filter(crate::models::Genre::id.is_in(linked)).order_by(crate::models::Genre::name).get().await?;
    let genres: Vec<Value> = genres.iter().map(|g| json!({ "name": g.name, "id": g.id.simple().to_string() })).collect();
    Ok(Json(Pascal(json!({ "genres": genres, "tags": [] }))))
}

/// `GET /get_utc_time`
pub async fn utc_time() -> Json<Pascal<Value>> {
    let now = laravel::now().to_string();
    Json(Pascal(json!({ "request_reception_time": now, "response_transmission_time": now })))
}

/// `POST /client_log/document`: the client's log goes to ours.
pub async fn client_log(Authenticated(user): Authenticated<User>, body: Bytes) -> Json<Pascal<Value>> {
    let name = format!("upload_{}_{}.log", user.name, laravel::now().timestamp().as_second());
    tracing::info!(file = %name, log = %String::from_utf8_lossy(&body), "client log");
    Json(Pascal(json!({ "file_name": name })))
}

#[laravel::query]
pub struct Playing {
    position_ticks: Option<i64>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
}

async fn record(user: &User, id: &str, query: Playing, stopped: bool) -> laravel::Result<Item> {
    let item = Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    let seconds = query.position_ticks.map(|t| t / resources::TICKS);
    UserItem::record(user.id, &item, Playback { seconds, audio_stream_index: query.audio_stream_index, subtitle_stream_index: query.subtitle_stream_index, stopped }).await?;
    Ok(item)
}

/// `POST /playing_items/{id}`: the old protocol, with the report in the query string.
pub async fn playing_start(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>) -> laravel::Result<StatusCode> {
    let item = record(&user, &id, query, false).await?;
    Activity::log("VideoPlayback", format!("{} is playing {}", user.name, item.name), Some(user.id), Some(item.id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /playing_items/{id}/progress`
pub async fn playing_progress(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>) -> laravel::Result<StatusCode> {
    record(&user, &id, query, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /playing_items/{id}`
pub async fn playing_stopped(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>) -> laravel::Result<StatusCode> {
    let item = record(&user, &id, query, true).await?;
    Activity::log("PlaybackStopped", format!("{} has finished playing {}", user.name, item.name), Some(user.id), Some(item.id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
