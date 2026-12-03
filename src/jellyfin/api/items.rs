use std::collections::HashMap;

use laravel::config::Section;
use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::{self, parse_id};
use crate::models::{Genre, Item, Library, Person, User, UserItem};

#[derive(Serialize)]
struct View<'a> {
    id: String,
    name: &'a str,
    server_id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    collection_type: &'a str,
    is_folder: bool,
    image_tags: Map<String, Value>,
    backdrop_image_tags: Vec<String>,
    location_type: &'static str,
    date_created: String,
    sort_name: String,
    display_preferences_id: String,
    child_count: i64,
    can_delete: bool,
    can_download: bool,
    enable_media_source_display: bool,
    play_access: &'static str,
    local_trailer_count: u8,
    special_feature_count: u8,
    user_data: Value,
}

#[laravel::query]
pub struct ItemQuery {
    parent_id: Option<String>,
    include_item_types: Option<String>,
    search_term: Option<String>,
    genres: Option<String>,
    ids: Option<String>,
    studios: Option<String>,
    studio_ids: Option<String>,
    is_favorite: Option<bool>,
    is_played: Option<bool>,
    filters: Option<String>,
    recursive: Option<bool>,
    sort_by: Option<String>,
    sort_order: Option<String>,
    start_index: Option<u64>,
    limit: Option<u64>,
    media_types: Option<String>,
    exclude_item_types: Option<String>,
    group_items: Option<bool>,
    person_ids: Option<String>,
}

/// A library as Jellyfin's `CollectionFolder`.
fn view(library: &Library, children: i64, server_id: &str) -> Value {
    let id = library.id.simple().to_string();
    json!(View {
        date_created: library.created_at.to_string(),
        sort_name: library.name.to_lowercase(),
        display_preferences_id: id.clone(),
        child_count: children,
        can_delete: false,
        can_download: false,
        enable_media_source_display: true,
        play_access: "Full",
        local_trailer_count: 0,
        special_feature_count: 0,
        user_data: json!({ "playback_position_ticks": 0, "play_count": 0, "is_favorite": false, "played": false, "key": id, "item_id": id }),
        id,
        name: &library.name,
        server_id,
        kind: "CollectionFolder",
        collection_type: &library.kind,
        is_folder: true,
        image_tags: Map::new(),
        backdrop_image_tags: Vec::new(),
        location_type: "FileSystem",
    })
}

/// `GET /user_views`: one entry per library.
pub async fn views(server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let libraries = Library::query().order_by(Library::name).get().await?;
    let counts: HashMap<Uuid, i64> = db::table("items")
        .select(("library_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_null() & !col("library_id").is_null())
        .group_by(["library_id"])
        .get::<LibraryCount>()
        .await?
        .into_iter()
        .map(|c| (c.library_id, c.children))
        .collect();
    let items: Vec<Value> = libraries.iter().map(|l| view(l, counts.get(&l.id).copied().unwrap_or(0), &server.id)).collect();
    let total_record_count = items.len() as u64;
    Ok(Json(Pascal(Page { items, total_record_count, start_index: 0 })))
}

/// The user's filters as conditions on items, one per clause.
pub(crate) async fn conditions(user: &User, query: &ItemQuery) -> laravel::Result<Vec<Condition>> {
    // Playlists show only to their owner, the users they are shared with, or everyone when open.
    let mut conds = vec![Item::primary_version_id.is_null(), Item::kind.ne("Playlist") | Item::open_access.eq(true) | Item::id.is_in(db::table("playlist_users").select(["playlist_id"]).filter(col("user_id").eq(user.id)))];
    if let Some(id) = query.parent_id.as_deref().and_then(parse_id) {
        let recursive = query.recursive == Some(true);
        let boxset = Item::query().filter(Item::id.eq(id) & Item::kind.eq("BoxSet")).exists().await?;
        let playlist = Item::query().filter(Item::id.eq(id) & Item::kind.eq("Playlist")).exists().await?;
        conds.push(match (Library::find(id).await?.is_some(), recursive) {
            _ if boxset => Item::id.is_in(db::table("collection_item").select(["item_id"]).filter(col("collection_id").eq(id))),
            _ if playlist => Item::id.is_in(db::table("playlist_entries").select(["item_id"]).filter(col("playlist_id").eq(id))),
            // Jellyfin lists under a library the collections holding one of its items.
            (true, true) => Item::library_id.eq(id)
                | Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").is_in(db::table("items").select(["id"]).filter(col("library_id").eq(id))))),
            (true, false) => Item::library_id.eq(id) & Item::parent_id.is_null(),
            (false, true) => Item::parent_id.eq(id) | Item::series_id.eq(id),
            (false, false) => Item::parent_id.eq(id),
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
    if let Some(term) = query.search_term.as_deref() {
        conds.push(Item::name.contains(term));
    }
    if let Some(ids) = query.person_ids.as_deref() {
        conds.push(Item::people.exists_where(Person::id.is_in(ids.split(',').filter_map(parse_id).collect::<Vec<_>>())));
    }
    if let Some(genres) = query.genres.as_deref() {
        conds.push(Item::genres.exists_where(Genre::name.is_in(genres.split('|').map(String::from).collect::<Vec<_>>())));
    }
    let mut studios: Vec<String> = query.studios.as_deref().map(|s| s.split('|').map(String::from).collect()).unwrap_or_default();
    if let Some(ids) = query.studio_ids.as_deref() {
        let wanted: Vec<&str> = ids.split(',').collect();
        studios.extend(crate::jellyfin::api::browse::studio_names(Vec::new()).await?.into_iter().filter(|n| wanted.contains(&resources::studio_id(n).as_str())));
    }
    if query.studios.is_some() || query.studio_ids.is_some() {
        conds.push(studios.iter().map(|n| Item::studios.json_contains(n.as_str())).reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new())));
    }
    if let Some(ids) = query.ids.as_deref() {
        conds.push(Item::id.is_in(ids.split(',').filter_map(parse_id).collect::<Vec<Uuid>>()));
    }
    let mut flags: Vec<&str> = query.filters.as_deref().unwrap_or_default().split(',').collect();
    if query.is_favorite == Some(true) {
        flags.push("IsFavorite");
    }
    if let Some(played) = query.is_played {
        flags.push(if played { "IsPlayed" } else { "IsUnplayed" });
    }
    for flag in flags {
        conds.push(match flag {
            "IsFavorite" => user_item(user, col("is_favorite").eq(true)),
            "IsPlayed" => user_item(user, col("played").eq(true)),
            "IsUnplayed" => !user_item(user, col("played").eq(true)),
            "IsResumable" => user_item(user, col("position_seconds").gt(0)),
            _ => continue,
        });
    }
    Ok(conds)
}

/// Items with a `user_item` row of this user matching `cond`.
fn user_item(user: &User, cond: Condition) -> Condition {
    Item::id.is_in(db::table("user_item").select(["item_id"]).filter(col("user_id").eq(user.id) & cond))
}

/// `GET /items`: a filtered, sorted page of items.
pub async fn index(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<Pascal<Page>>> {
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let total_record_count = base.count().await?;
    let column = match query.sort_by.as_deref() {
        Some("DateCreated") => "created_at",
        Some("PremiereDate") => "premiere_date",
        Some("ProductionYear") => "year",
        Some("CommunityRating") => "community_rating",
        Some("Runtime") => "runtime_seconds",
        _ => "sort_name",
    };
    let start_index = query.start_index.unwrap_or(0);
    let items = if query.sort_by.as_deref() == Some("Random") {
        base.order_by(db::random())
    } else if query.sort_order.as_deref() == Some("Descending") {
        base.order_by(col(column).desc())
    } else {
        base.order_by(col(column).asc())
    };
    let items = match query.limit {
        Some(limit) => items.offset(start_index).limit(limit),
        None => items.offset(start_index),
    }
    .get()
    .await?;
    let items = listing::resources(&items, &user, &server.id).await?;
    Ok(Json(Pascal(Page { items, total_record_count, start_index })))
}

/// `GET /items/{id}`: one item with its genres.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    let id = parse_id(&id).or_abort(404)?;
    if let Some(library) = Library::find(id).await? {
        let children = Item::query().filter(Item::library_id.eq(id) & Item::parent_id.is_null()).count().await?;
        return Ok(Json(Pascal(view(&library, children as i64, &server.id))));
    }
    if let Some(person) = Person::find(id).await? {
        let mut resource = crate::jellyfin::api::browse::person_json(&person, &server.id);
        // The client shows a section per kind with a non-zero count.
        for (kind, key) in [("Movie", "movie_count"), ("Series", "series_count"), ("Episode", "episode_count")] {
            resource[key] = json!(Item::query().filter(Item::kind.eq(kind) & Item::people.exists_where(Person::id.eq(id))).count().await?);
        }
        return Ok(Json(Pascal(resource)));
    }
    let item = Item::query().with(Item::genres).with(Item::people).find_or_fail(id).await?;
    let mut resource = listing::resources(std::slice::from_ref(&item), &user, &server.id).await?.into_iter().next().or_abort(404)?;
    resource["can_delete"] = json!(super::deletion::allowed(&user, &item));
    if item.media.is_some() {
        let culture = resources::culture().await?;
        let sources: Vec<Value> = super::versions::of(&item).await?.iter().map(|v| resources::media_source(v, &culture)).collect();
        resource["chapters"] = sources[0]["chapters"].clone();
        resource["media_streams"] = sources[0]["media_streams"].clone();
        resource["media_source_count"] = json!(sources.len());
        resource["media_sources"] = json!(sources);
    }
    Ok(Json(Pascal(resource)))
}

/// `GET /users/{user_id}/items/{id}`: the user comes from the token, not the path.
pub async fn show_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, server: Section<Server>) -> laravel::Result<Json<Pascal<Value>>> {
    show(user, Params(id), server).await
}

/// `GET /items/latest`: the newest movies and episodes, as a plain array.
pub async fn latest(Authenticated(user): Authenticated<User>, Query(mut query): Query<ItemQuery>, server: Section<Server>) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    query.recursive = Some(true);
    let limit = query.limit.unwrap_or(16);
    let mut conds = conditions(&user, &query).await?;
    conds.push(Item::kind.is_in(["Movie", "Episode"]));
    let grouped = query.group_items != Some(false);
    // Ids first: only the few items shown are loaded whole.
    let newest: Vec<Uuid> = conds
        .into_iter()
        .fold(Item::query(), |q, c| q.filter(c))
        .order_by(Item::created_at.desc())
        .limit(if grouped { limit * 10 } else { limit })
        .pluck(Item::id)
        .await?;
    let series: HashMap<Uuid, Option<Uuid>> = db::table("items").select(["id", "series_id"]).filter(col("id").is_in(&newest)).get::<(Uuid, Option<Uuid>)>().await?.into_iter().collect();
    let mut shown: Vec<Uuid> = Vec::new();
    for id in &newest {
        let series_of = series.get(id).copied().flatten();
        let several = grouped && series_of.is_some_and(|s| newest.iter().filter(|o| series.get(o).copied().flatten() == Some(s)).count() > 1);
        // Like Jellyfin, several new episodes of one series show as the series, where the first of them stood.
        let pick = if several { series_of.unwrap_or(*id) } else { *id };
        if !shown.contains(&pick) {
            shown.push(pick);
        }
    }
    shown.truncate(limit as usize);
    let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&shown)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let items: Vec<Item> = shown.iter().filter_map(|id| loaded.remove(id)).collect();
    Ok(Json(Pascal(listing::resources(&items, &user, &server.id).await?)))
}

/// `GET /user_items/resume`: items with a saved position, most recently played first; like Jellyfin, played ones count too.
pub async fn resume(Authenticated(user): Authenticated<User>, server: Section<Server>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<Pascal<Page>>> {
    // Every playable item here is a video: an audio or book row is empty.
    let videos = query.media_types.as_deref().is_none_or(|types| types.is_empty() || types.split(',').any(|t| t.eq_ignore_ascii_case("Video")));
    if !videos {
        return Ok(Json(Pascal(Page { items: Vec::new(), total_record_count: 0, start_index: 0 })));
    }
    let data = UserItem::query().filter(UserItem::user_id.eq(user.id) & UserItem::position_seconds.gt(0));
    let total_record_count = data.count().await?;
    let data = data.order_by(UserItem::last_played_at.desc());
    let rows = match query.limit {
        Some(limit) => data.limit(limit).get().await?,
        None => data.get().await?,
    };
    let ids: Vec<Uuid> = rows.iter().map(|row| row.item_id).collect();
    let mut by_id: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&ids)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let items: Vec<Item> = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    let items = listing::resources(&items, &user, &server.id).await?;
    Ok(Json(Pascal(Page { items, total_record_count, start_index: 0 })))
}

#[derive(db::FromRow)]
struct LibraryCount {
    library_id: Uuid,
    children: i64,
}
