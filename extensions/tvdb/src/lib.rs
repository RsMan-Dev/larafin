//! Adds TheTVDB's overviews, ratings, networks, artwork and episode numbering to series, seasons and episodes.

mod api;
mod model;

use std::collections::HashMap;

use larafin_sdk::{Extension, RemoteImage};
use serde::Deserialize;
use serde_json::Value;

use model::Brief;

#[derive(Deserialize)]
#[serde(default)]
pub struct Settings {
    api_key: String,
    pin: String,
    language: String,
    country: String,
    order: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { api_key: String::new(), pin: String::new(), language: "eng".into(), country: "usa".into(), order: "default".into() }
    }
}

struct Found {
    fields: Value,
    images: Vec<RemoteImage>,
}

/// The fields and images of an item: a series by its ids (or its name), a season or an episode by its series' ids.
fn resolve(text: &str, settings: &Settings) -> Result<Option<Found>, String> {
    let item: Brief = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if settings.api_key.is_empty() {
        return Ok(None);
    }
    let language = model::iso3(&settings.language);
    match item.kind.as_str() {
        "Series" => {
            let known = known_id(&item.provider_ids, settings)?;
            let found = match known {
                Some(id) => Some(id),
                None => api::search(settings, &item.name, item.production_year)?,
            };
            let Some(id) = found else { return Ok(None) };
            let Some(series) = api::series(settings, id)? else { return Ok(None) };
            let table = api::artwork_types(settings).ok().flatten().map(|types| model::series_art(&types)).filter(|art| !art.is_empty());
            let table = table.unwrap_or_else(|| model::SERIES_ART.to_vec());
            Ok(Some(Found {
                fields: model::series_fields(&series, id, &language, &settings.country),
                images: model::images(&series.artworks, &table, &language),
            }))
        }
        "Season" => {
            let Some(series) = known_id(&item.series_provider_ids, settings)? else { return Ok(None) };
            let (Some(series), Some(number)) = (api::series(settings, series)?, item.index_number) else { return Ok(None) };
            let Some(id) = model::season_id(&series, number) else { return Ok(None) };
            let Some(season) = api::season(settings, id)? else { return Ok(None) };
            Ok(Some(Found { fields: model::season_fields(&season, id, &language), images: model::single("Primary", season.image.as_deref()) }))
        }
        "Episode" => {
            let Some(series) = known_id(&item.series_provider_ids, settings)? else { return Ok(None) };
            let (Some(season), Some(number)) = (item.parent_index_number, item.index_number) else { return Ok(None) };
            let Some(id) = api::episode_id(settings, series, &settings.order, season, number)? else { return Ok(None) };
            let Some(episode) = api::episode(settings, id)? else { return Ok(None) };
            Ok(Some(Found { fields: model::episode_fields(&episode, id, &language), images: model::single("Thumb", episode.image.as_deref()) }))
        }
        _ => Ok(None),
    }
}

/// The TheTVDB id of the ids given, or the one TheTVDB has for their IMDb id.
fn known_id(ids: &HashMap<String, String>, settings: &Settings) -> Result<Option<u64>, String> {
    if let Some(id) = ids.get("Tvdb").and_then(|id| id.parse::<u64>().ok()) {
        return Ok(Some(id));
    }
    match ids.get("Imdb") {
        Some(imdb) => api::remote(settings, imdb),
        None => Ok(None),
    }
}

pub struct Tvdb;

impl Extension for Tvdb {
    fn item_metadata(item: String) -> Result<Option<String>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        Ok(resolve(&item, &settings)?.map(|found| found.fields.to_string()))
    }

    fn item_images(item: String) -> Result<Vec<RemoteImage>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        Ok(resolve(&item, &settings)?.map(|found| found.images).unwrap_or_default())
    }
}

larafin_sdk::export!(Tvdb);
