use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_defaults::defaults;
use larafin_db::{Image, Item, User};
use larafin_item_query::{ItemQuery, searched};
use larafin_item_search::Hit;
use larafin_json::Json;
use larafin_names::Paging;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SearchHint {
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
        let tag = |kind| larafin_item_resources::image(item, kind, 0).map(Image::cache_tag);
        let mut hint = Self::named(item.id.simple().to_string(), &item.name, &item.kind, tag("Primary"));
        hint.production_year = item.year;
        hint.index_number = item.index_number;
        hint.parent_index_number = item.parent_index_number;
        hint.media_type = match item.kind.as_str() {
            "Audio" => "Audio",
            "Movie" | "Episode" | "Video" | "Trailer" => "Video",
            _ => "Unknown",
        };
        hint.is_folder = (!item.leaf()).then_some(true);
        hint.thumb_image_tag = tag("Thumb");
        hint.artists = item.artists.as_ref().map(|a| a.value().clone()).unwrap_or_default();
        hint.backdrop_image_tag = tag("Backdrop");
        hint.series = series;
        hint.run_time_ticks = larafin_item_resources::run_time_ticks(item);
        hint
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SearchHints {
    search_hints: Vec<SearchHint>,
    total_record_count: u64,
}

/// The `include*` flags of `/search/hints`: which names and media the hints keep.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HintKinds {
    #[serde(default = "defaults::yes")]
    include_people: bool,
    #[serde(default = "defaults::yes")]
    include_genres: bool,
    #[serde(default = "defaults::yes")]
    include_studios: bool,
    #[serde(default = "defaults::yes")]
    include_artists: bool,
    #[serde(default = "defaults::yes")]
    include_media: bool,
}

impl HintKinds {
    /// The item query with the kinds these flags leave out: excluded by name, and with `includeMedia` off, only the named kinds.
    fn apply(&self, mut query: ItemQuery) -> ItemQuery {
        let named = [(self.include_people, "Person"), (self.include_genres, "Genre,MusicGenre"), (self.include_studios, "Studio"), (self.include_artists, "MusicArtist")];
        let off: Vec<&str> = named.iter().filter(|(on, _)| !*on).map(|(_, kinds)| *kinds).collect();
        if !off.is_empty() {
            let excluded = off.join(",");
            query.exclude_item_types = Some(match query.exclude_item_types.take() { Some(list) => format!("{list},{excluded}"), None => excluded });
        }
        let on: Vec<&str> = named.iter().filter(|(on, _)| *on).map(|(_, kinds)| *kinds).collect();
        if !self.include_media && query.include_item_types.is_none() && !on.is_empty() {
            query.include_item_types = Some(on.join(","));
        }
        query
    }
}

/// `GET /search/hints`: the items, people, genres and studios matching the term, best match first; like Jellyfin, a missing term is a 400.
/// Jellyfin takes the best `limit` matches (100 without one), then pages through them: the total counts those.
pub(crate) async fn hints(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(kinds): Query<HintKinds>) -> laravel::Result<Json<SearchHints>> {
    let user = choice.user(me).await?;
    let term = searched(&query).or_abort(400)?.to_owned();
    let query = kinds.apply(query);
    let limit = page.limit.unwrap_or(100);
    let mut found = larafin_item_search::candidates(&user, &query, &term, limit).await?;
    // Jellyfin keeps its item query's order, by sort name, within a score; the engine's rank comes first.
    found.sort_by(|a, b| b.score.cmp(&a.score).then(a.rank.cmp(&b.rank)).then_with(|| a.sort.cmp(&b.sort)));
    let total_record_count = found.len() as u64;
    let series_ids: Vec<Uuid> = found.iter().filter_map(|c| match &c.hit { Hit::Item(i) => i.series_id, _ => None }).collect();
    let series: HashMap<Uuid, String> = if series_ids.is_empty() { HashMap::new() } else { db::table("items").select(["id", "name"]).filter(col("id").is_in(&series_ids)).get::<(Uuid, String)>().await?.into_iter().collect() };
    let search_hints: Vec<SearchHint> = found.into_iter().skip(page.start_index as usize).map(|c| match c.hit {
        Hit::Item(i) => SearchHint::of(&i, i.series_id.and_then(|id| series.get(&id).cloned())),
        Hit::Person(p) => SearchHint::named(p.id.simple().to_string(), &p.name, "Person", p.images.as_ref().and_then(|images| images.iter().find(|i| i.kind == "Primary")).map(Image::cache_tag)),
        Hit::Genre(id, name) => SearchHint::named(id.simple().to_string(), &name, "Genre", None),
        Hit::Studio(name) => SearchHint::named(larafin_item_resources::studio_id(&name), &name, "Studio", None),
    }).collect();
    Ok(Json(SearchHints { search_hints, total_record_count }))
}
