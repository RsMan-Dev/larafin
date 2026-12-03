//! `/videos/{id}/trickplay/{width}/…`: the seek thumbnails `GenerateTrickplay` made.

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::jellyfin::resources;
use crate::jobs::trickplay::{INTERVAL_MS, TILES};
use crate::models::Item;

/// The `Trickplay` field of an item: `{source id: {width: info}}`, written as Jellyfin spells it.
pub fn info(item: &Item) -> Option<Value> {
    let t = item.media.as_ref()?.get("trickplay")?;
    let info = json!({ "Width": t["width"], "Height": t["height"], "TileWidth": TILES, "TileHeight": TILES,
        "ThumbnailCount": t["count"], "Interval": INTERVAL_MS, "Bandwidth": t["bandwidth"] });
    Some(json!({ item.id.simple().to_string(): { t["width"].to_string(): info } }))
}

async fn generated(id: &str, width: i64) -> laravel::Result<(Item, Value)> {
    let item = Item::find(resources::parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    let t = item.media.as_ref().and_then(|m| m.get("trickplay")).filter(|t| t["width"] == width).cloned().or_abort(404)?;
    Ok((item, t))
}

/// `GET /videos/{id}/trickplay/{width}/tiles.m3u8`: an image-only HLS playlist, one tile per entry.
pub async fn playlist(Params((id, width)): Params<(String, i64)>, request: Request) -> laravel::Result<Response> {
    let (item, t) = generated(&id, width).await?;
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let (per_tile, count) = (TILES * TILES, t["count"].as_i64().unwrap_or(0));
    let runtime = f64::from(item.runtime_seconds.unwrap_or(0));
    let tile_seconds = (per_tile * INTERVAL_MS) as f64 / 1000.0;
    let mut out = format!("#EXTM3U\n#EXT-X-TARGETDURATION:{}\n#EXT-X-VERSION:7\n#EXT-X-MEDIA-SEQUENCE:1\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-IMAGES-ONLY\n\n", tile_seconds.ceil());
    for tile in 0..t["tiles"].as_i64().unwrap_or(0) {
        let length = (runtime - tile as f64 * tile_seconds).clamp(0.0, tile_seconds);
        let thumbnails = (count - tile * per_tile).clamp(0, per_tile);
        out += &format!("#EXTINF:{length:.3},\n#EXT-X-TILES:RESOLUTION={}x{},LAYOUT={TILES}x{TILES},DURATION={}\n{tile}.jpg{query}\n",
            t["width"], t["height"], length / thumbnails.max(1) as f64);
    }
    Ok((out + "#EXT-X-ENDLIST\n").with_header("content-type", "application/x-mpegURL"))
}

/// `GET /videos/{id}/trickplay/{width}/{index}.jpg`
pub async fn tile(Params((id, width, file)): Params<(String, i64, String)>) -> laravel::Result<Response> {
    let (item, _) = generated(&id, width).await?;
    let index: u32 = file.trim_end_matches(".jpg").parse().ok().or_abort(404)?;
    let bytes = laravel::storage::disk("local")?.get(&format!("trickplay/{}/{width}/{index}.jpg", item.id.simple())).await.ok().or_abort(404)?;
    Ok(bytes.with_header("content-type", "image/jpeg"))
}
