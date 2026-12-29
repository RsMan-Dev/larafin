//! `/videos/{id}/trickplay/{width}/…`: the seek thumbnails `GenerateTrickplay` made.

use laravel::prelude::*;

use larafin_db::{Item, Trickplay, User};
use larafin_media_answers::media;
use larafin_openapi::UseApi;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    media_source_id: Option<String>,
}

/// The trickplay of the version `MediaSourceId` names, as Jellyfin's; the item's own without one.
async fn generated(user: &User, id: &str, width: i64, source: Option<&str>) -> laravel::Result<(Item, Trickplay)> {
    let mut item = larafin_item_query::find_visible(larafin_ids::parse_id(id).or_abort(404)?, user).await?.or_abort(404)?;
    item.load(Item::media).await?;
    let item = larafin_playback::pick(item, source).await?;
    let t = item.media_data().and_then(|m| m.trickplays().find(|t| t.width == width).cloned()).or_abort(404)?;
    Ok((item, t))
}

/// `GET /videos/{id}/trickplay/{width}/tiles.m3u8`: an image-only HLS playlist, one tile per entry.
pub async fn playlist(Authenticated(user): Authenticated<User>, Params((id, width)): Params<(String, i64)>, Query(q): Query<Source>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let (item, t) = generated(&user, &id, width, q.media_source_id.as_deref()).await?;
    let token = larafin_accounts::token(&request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).unwrap_or_default();
    let source = q.media_source_id.clone().unwrap_or_else(|| item.id.simple().to_string());
    let query = format!("?MediaSourceId={source}&ApiKey={token}");
    let (cols, rows, interval) = t.grid();
    let (per_tile, count) = (cols * rows, t.count);
    let runtime = f64::from(item.runtime_seconds.unwrap_or(0));
    let tile_seconds = (per_tile * interval) as f64 / 1000.0;
    let mut out = format!("#EXTM3U\n#EXT-X-TARGETDURATION:{}\n#EXT-X-VERSION:7\n#EXT-X-MEDIA-SEQUENCE:1\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-IMAGES-ONLY\n\n", tile_seconds.ceil());
    for tile in 0..t.tiles {
        let length = (runtime - tile as f64 * tile_seconds).clamp(0.0, tile_seconds);
        let thumbnails = (count - tile * per_tile).clamp(0, per_tile);
        out += &format!("#EXTINF:{length:.3},\n#EXT-X-TILES:RESOLUTION={}x{},LAYOUT={cols}x{rows},DURATION={}\n{tile}.jpg{query}\n",
            t.width, t.height, length / thumbnails.max(1) as f64);
    }
    Ok((out + "#EXT-X-ENDLIST\n").with_header("content-type", "application/x-mpegURL").into())
}

/// `GET /videos/{id}/trickplay/{width}/{index}.jpg`
pub async fn tile(Authenticated(user): Authenticated<User>, Params((id, width, file)): Params<(String, i64, String)>, Query(q): Query<Source>) -> laravel::Result<UseApi<Response, media::Image>> {
    let (item, _) = generated(&user, &id, width, q.media_source_id.as_deref()).await?;
    let index: u32 = file.trim_end_matches(".jpg").parse().ok().or_abort(404)?;
    let bytes = laravel::storage::disk("local")?.get(&format!("trickplay/{}/{width}/{index}.jpg", item.id.simple())).await.ok().or_abort(404)?;
    Ok(bytes.with_header("content-type", "image/jpeg").with_header("content-disposition", "attachment").into())
}
