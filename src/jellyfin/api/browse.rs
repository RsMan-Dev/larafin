use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::items::{ItemQuery, conditions};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, parse_id};
use crate::models::{Genre, Item, Person, User};

/// Paging and the name search, read from the same query string as `ItemQuery`.
#[laravel::query]
pub struct Paging {
    search_term: Option<String>,
    pub(crate) start_index: Option<u64>,
    pub(crate) limit: Option<u64>,
}

fn genre_json(genre: &Genre, server_id: &str) -> Value {
    json!({ "name": genre.name, "id": genre.id.simple().to_string(), "server_id": server_id, "type": "Genre", "is_folder": false, "image_tags": {}, "location_type": "FileSystem", "media_type": "Unknown" })
}

pub(crate) fn person_json(person: &Person, server_id: &str) -> Value {
    let primary = person.images.as_ref().and_then(Value::as_array).and_then(|images| images.iter().find(|i| i["type"] == "Primary")).map(resources::image_tag);
    let image_tags = primary.as_ref().map_or(json!({}), |tag| json!({ "Primary": tag }));
    json!({ "name": person.name, "id": person.id.simple().to_string(), "server_id": server_id, "type": "Person", "primary_image_tag": primary, "image_tags": image_tags, "location_type": "FileSystem" })
}

/// `GET /genres`: genres with at least one item matching the filters, by name.
pub async fn genres(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let linked = db::table("genre_item").select(["genre_id"]).filter(col("item_id").is_in(matching.select_column(Item::id)));
    let base = Genre::query().filter(Genre::id.is_in(linked));
    let total_record_count = base.count().await?;
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(Genre::name).offset(start_index);
    let genres = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let items: Vec<Value> = genres.iter().map(|g| genre_json(g, &server.id)).collect();
    Ok(Json(Pascal(Page { items, total_record_count, start_index })))
}

/// `GET /genres/{name}`: one genre, or 404.
pub async fn genre(_: Authenticated<User>, Params(name): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    let genre = Genre::query().filter(Genre::name.eq(name)).first_or_fail().await?;
    Ok(Json(Pascal(genre_json(&genre, &server.id))))
}

/// `GET /persons`: every person, by name, with a primary image tag when one is stored.
pub async fn persons(_: Authenticated<User>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let mut base = Person::query();
    if let Some(term) = page.search_term.as_deref() {
        base = base.filter(Person::name.contains(term));
    }
    let total_record_count = base.count().await?;
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(Person::name).offset(start_index);
    let people = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let items: Vec<Value> = people.iter().map(|p| person_json(p, &server.id)).collect();
    Ok(Json(Pascal(Page { items, total_record_count, start_index })))
}

/// `GET /persons/{name}`: one person, or 404.
pub async fn person(_: Authenticated<User>, Params(name): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    let person = Person::query().filter(Person::name.eq(name)).first_or_fail().await?;
    Ok(Json(Pascal(person_json(&person, &server.id))))
}

/// `GET /items/{id}/similar`: random items of the same kind that share a genre with this one.
pub async fn similar(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let id = parse_id(&id).or_abort(404)?;
    let item = Item::query().find_or_fail(id).await?;
    let own = db::table("genre_item").select(["genre_id"]).filter(col("item_id").eq(id));
    let shared = db::table("genre_item").select(["item_id"]).filter(col("genre_id").is_in(own));
    let items = Item::query()
        .filter(Item::kind.eq(item.kind.as_str()) & Item::id.ne(id) & Item::id.is_in(shared))
        .order_by(db::random())
        .limit(page.limit.unwrap_or(12))
        .get()
        .await?;
    let total_record_count = items.len() as u64;
    let items = listing::resources(&items, &user, &server.id).await?;
    Ok(Json(Pascal(Page { items, total_record_count, start_index: 0 })))
}

/// `GET /search/hints`: the first items whose name contains the term.
pub async fn hints(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>) -> laravel::Result<Json<Pascal<Value>>> {
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let total_record_count = base.count().await?;
    let items = base.order_by(Item::sort_name).limit(page.limit.unwrap_or(20)).get().await?;
    let search_hints: Vec<Value> = items
        .iter()
        .map(|item| {
            json!({
                "item_id": item.id.simple().to_string(), "id": item.id.simple().to_string(), "name": item.name, "type": item.kind,
                "production_year": item.year, "primary_image_tag": resources::image(item, "Primary", 0).map(resources::image_tag),
                "series_name": null, "run_time_ticks": item.runtime_seconds.map(resources::ticks),
            })
        })
        .collect();
    Ok(Json(Pascal(json!({ "search_hints": search_hints, "total_record_count": total_record_count }))))
}

/// `GET /items/filters`: the genres, official ratings and years of the items under a parent.
pub async fn filters(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Pascal<Value>>> {
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let linked = db::table("genre_item").select(["genre_id"]).filter(col("item_id").is_in(matching.clone().select_column(Item::id)));
    let genres: Vec<String> = Genre::query().filter(Genre::id.is_in(linked)).order_by(Genre::name).pluck(Genre::name).await?;
    let ratings: Vec<String> = matching.clone().filter(!Item::official_rating.is_null()).distinct().order_by(Item::official_rating).pluck(Item::official_rating).await?.into_iter().flatten().collect();
    let years: Vec<i32> = matching.filter(!Item::year.is_null()).distinct().order_by(Item::year).pluck(Item::year).await?.into_iter().flatten().collect();
    Ok(Json(Pascal(json!({ "genres": genres, "tags": [], "official_ratings": ratings, "years": years }))))
}

fn studio_json(name: &str, server_id: &str) -> Value {
    json!({ "name": name, "id": resources::studio_id(name), "server_id": server_id, "type": "Studio", "is_folder": false, "image_tags": {}, "location_type": "FileSystem" })
}

/// Distinct studio names of the items matching `query`, sorted.
pub(crate) async fn studio_names(conds: Vec<db::Condition>) -> laravel::Result<std::collections::BTreeSet<String>> {
    let lists: Vec<Option<Value>> = conds.into_iter().fold(Item::query(), |q, c| q.filter(c)).filter(!Item::studios.is_null()).distinct().pluck(Item::studios).await?;
    Ok(lists.iter().flatten().filter_map(Value::as_array).flatten().filter_map(Value::as_str).map(String::from).collect())
}

/// `GET /studios`: studios of the items matching the filters, by name.
pub async fn studios(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let matching = conditions(&user, &query).await?;
    let term = page.search_term.as_deref().map(str::to_lowercase);
    let names: Vec<String> = studio_names(matching).await?.into_iter().filter(|n| term.as_ref().is_none_or(|t| n.to_lowercase().contains(t))).collect();
    let start_index = page.start_index.unwrap_or(0);
    let items: Vec<Value> = names.iter().skip(start_index as usize).take(page.limit.unwrap_or(u64::MAX) as usize).map(|n| studio_json(n, &server.id)).collect();
    Ok(Json(Pascal(Page { items, total_record_count: names.len() as u64, start_index })))
}

/// `GET /studios/{name}`: one studio, or 404.
pub async fn studio(_: Authenticated<User>, Params(name): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    Item::query().filter(Item::studios.json_contains(name.as_str())).exists().await?.then_some(()).or_abort(404)?;
    Ok(Json(Pascal(studio_json(&name, &server.id))))
}

/// `GET /items/counts`: what the server holds, by type; music, books and TV programs never exist here.
pub async fn counts(_: Authenticated<User>) -> laravel::Result<Json<Pascal<Value>>> {
    let mut counts = json!({ "artist_count": 0, "program_count": 0, "trailer_count": 0, "song_count": 0, "album_count": 0, "music_video_count": 0, "book_count": 0 });
    for (key, kind) in [("movie_count", "Movie"), ("series_count", "Series"), ("episode_count", "Episode"), ("box_set_count", "BoxSet")] {
        counts[key] = json!(Item::query().filter(Item::kind.eq(kind)).count().await?);
    }
    counts["item_count"] = json!(Item::query().filter(Item::kind.is_in(["Movie", "Series", "Episode", "BoxSet"])).count().await?);
    Ok(Json(Pascal(counts)))
}

/// Media segments, intros and channels: an empty page.
pub async fn empty_page() -> Json<Pascal<Page>> {
    Json(Pascal(Page { items: Vec::new(), total_record_count: 0, start_index: 0 }))
}

/// Special features and local trailers: an empty array.
pub async fn empty_list() -> Json<Pascal<Vec<Value>>> {
    Json(Pascal(Vec::new()))
}

/// `GET /items/{id}/theme_media`: no theme songs or videos.
pub async fn theme_media(Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    let owner_id = parse_id(&id).or_abort(404)?.simple().to_string();
    let empty = || json!({ "items": [], "total_record_count": 0, "start_index": 0, "owner_id": owner_id });
    Ok(Json(Pascal(json!({ "theme_videos_result": empty(), "theme_songs_result": empty(), "soundtrack_songs_result": empty() }))))
}
