//! What a hook receives of an item: its ids, its place in its show, its length and its chapters, as the JSON the extensions read.

use std::collections::BTreeMap;

use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::{Document, Item};

/// What a hook receives of an item: its ids, place in its show, length and chapters.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Brief {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    series_id: Option<String>,
    season_id: Option<String>,
    parent_index_number: Option<i32>,
    index_number: Option<i32>,
    production_year: Option<i32>,
    run_time_ticks: Option<i64>,
    provider_ids: BTreeMap<String, String>,
    series_provider_ids: BTreeMap<String, String>,
    genres: Vec<String>,
    artists: Vec<String>,
    album_artist: Option<String>,
    album: Option<String>,
    chapters: Vec<BriefChapter>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct BriefChapter {
    start_position_ticks: i64,
    name: Option<String>,
}

pub async fn brief(item: &Item) -> laravel::Result<Brief> {
    let chapters = match item.media_id {
        Some(id) => Document::find(id).await?.map(|d| d.data.chapters.clone()).unwrap_or_default(),
        None => Vec::new(),
    };
    let series_provider_ids = match item.series_id {
        Some(id) => Item::find(id).await?.and_then(|s| s.provider_ids.map(|p| p.value().clone())).unwrap_or_default(),
        None => BTreeMap::new(),
    };
    let (album, album_artist) = match item.parent_id.filter(|_| item.kind == "Audio") {
        Some(id) => Item::find(id).await?.map_or((None, None), |a| (Some(a.name.clone()), larafin_item_resources::album_artist_names(&a).first().cloned())),
        None => (None, None),
    };
    let simple = |id: Uuid| id.simple().to_string();
    Ok(Brief {
        id: simple(item.id),
        name: item.name.clone(),
        kind: item.kind.clone(),
        series_id: item.series_id.map(simple),
        season_id: item.parent_id.filter(|_| item.kind == "Episode").map(simple),
        parent_index_number: item.parent_index_number,
        index_number: item.index_number,
        production_year: item.year,
        run_time_ticks: item.duration_ticks,
        provider_ids: item.provider_ids.clone().map(|p| p.value().clone()).unwrap_or_default(),
        series_provider_ids,
        genres: item.genres().get().await?.into_iter().map(|g| g.name).collect(),
        artists: larafin_item_resources::artist_names(item).to_vec(),
        album_artist,
        album,
        chapters: chapters.into_iter().map(|c| BriefChapter { start_position_ticks: (c.start_seconds * 10_000_000.0) as i64, name: c.name }).collect(),
    })
}

pub(crate) async fn brief_json(item: &Item) -> laravel::Result<String> {
    Ok(serde_json::to_string(&brief(item).await?)?)
}
