//! Adds IMDb and critic ratings from OMDb to movies and series, with their rating and year when the item lacks them.

mod api;
mod model;

use std::collections::HashMap;

use larafin_sdk::Extension;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default)]
pub struct Settings {
    api_key: String,
    fill_overview: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { api_key: String::new(), fill_overview: false }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Brief {
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    production_year: Option<i32>,
    official_rating: Option<String>,
    #[serde(default)]
    provider_ids: HashMap<String, String>,
}

pub struct Omdb;

impl Extension for Omdb {
    fn item_metadata(item: String) -> Result<Option<String>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        let brief: Brief = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        if settings.api_key.is_empty() || !matches!(brief.kind.as_str(), "Movie" | "Series") {
            return Ok(None);
        }
        Ok(api::lookup(&settings, &brief)?.map(|answer| model::fields(&answer, &brief, settings.fill_overview).to_string()))
    }
}

larafin_sdk::export!(Omdb);
