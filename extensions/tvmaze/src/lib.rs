//! Adds TVmaze's overviews, ratings, networks and dates to series, seasons and episodes.

mod api;
mod model;

use larafin_sdk::Extension;
use serde_json::Value;

use model::Brief;

/// The fields of an item: a series by its ids (or its name), a season or an episode by its series' ids.
fn resolve(text: &str) -> Result<Option<Value>, String> {
    let item: Brief = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match item.kind.as_str() {
        "Series" => Ok(api::find(&item.provider_ids, &item.name, item.production_year)?.map(|show| model::series_fields(&show))),
        "Season" => {
            let Some(show) = api::find(&item.series_provider_ids, "", None)? else { return Ok(None) };
            let Some(number) = item.index_number else { return Ok(None) };
            let seasons = api::seasons(show.id)?;
            Ok(seasons.iter().find(|season| season.number == Some(number)).map(model::season_fields))
        }
        "Episode" => {
            let Some(show) = api::find(&item.series_provider_ids, "", None)? else { return Ok(None) };
            let (Some(season), Some(number)) = (item.parent_index_number, item.index_number) else { return Ok(None) };
            Ok(api::episode(show.id, season, number)?.map(|episode| model::episode_fields(&episode)))
        }
        _ => Ok(None),
    }
}

pub struct Tvmaze;

impl Extension for Tvmaze {
    fn item_metadata(item: String) -> Result<Option<String>, String> {
        Ok(resolve(&item)?.map(|fields| fields.to_string()))
    }
}

larafin_sdk::export!(Tvmaze);
