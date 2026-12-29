//! `/videos/{id}/trickplay/{width}/…`: the seek thumbnails `GenerateTrickplay` made.

use std::collections::HashMap;

use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::Media;

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct TrickplayInfo {
    pub width: i64,
    pub height: i64,
    pub tile_width: i64,
    pub tile_height: i64,
    pub thumbnail_count: i64,
    pub interval: i64,
    pub bandwidth: i64,
}

/// The `Trickplay` field of an item: `{source id: {width: info}}`, written as Jellyfin spells it.
pub(crate) fn info(id: Uuid, media: Option<&Media>) -> Option<HashMap<String, HashMap<String, TrickplayInfo>>> {
    let by_width: HashMap<String, TrickplayInfo> = media?.trickplays().map(|t| {
        let (tile_width, tile_height, interval) = t.grid();
        (t.width.to_string(), TrickplayInfo { width: t.width, height: t.height, tile_width, tile_height, thumbnail_count: t.count, interval, bandwidth: t.bandwidth })
    }).collect();
    (!by_width.is_empty()).then(|| HashMap::from([(id.simple().to_string(), by_width)]))
}
