//! Subtitles added by hand (`POST /videos/{id}/subtitles`), their removal, and the HLS wrapper of a text track.

use base64::Engine;
use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use serde_json::{Value, json};

use crate::jellyfin::resources;
use crate::models::{Item, User};

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    if !user.is_admin && resources::policy(user)["enable_subtitle_management"] != true {
        return Err(laravel::abort(403));
    }
    Item::find(resources::parse_id(id).or_abort(404)?).await?.or_abort(404)
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct Upload {
    language: String,
    format: String,
    #[serde(default)]
    is_forced: bool,
    #[serde(default)]
    is_hearing_impaired: bool,
    data: String,
}

/// `POST /videos/{id}/subtitles`: kept on the local disk, the library stays read-only.
pub async fn upload(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let mut item = editable(&user, &id).await?;
    let input: Upload = request.parse()?;
    let format = input.format.to_ascii_lowercase();
    if !["srt", "vtt", "ass", "ssa", "sub"].contains(&format.as_str()) {
        return Err(laravel::abort(400));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(input.data.trim()).ok().or_abort(400)?;
    let mut media = item.media.clone().unwrap_or_else(|| json!({ "streams": [] }));
    let streams = media["streams"].as_array_mut().or_abort(400)?;
    let index = streams.iter().filter_map(|s| s["index"].as_i64()).max().map_or(0, |i| i + 1);
    let path = format!("subtitles/uploaded/{}-{index}.{format}", item.id.simple());
    storage::disk("local")?.put(&path, bytes).await?;
    streams.push(json!({ "index": index, "type": "Subtitle", "codec": format, "language": input.language, "title": null, "is_default": false,
        "is_forced": input.is_forced, "is_hearing_impaired": input.is_hearing_impaired, "is_external": true, "uploaded": true, "path": path }));
    update!(item { media: Some(media) }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /videos/{id}/subtitles/{index}`: only tracks added here; files beside the video are the library's.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params((id, index)): Params<(String, i64)>) -> laravel::Result<StatusCode> {
    let mut item = editable(&user, &id).await?;
    let mut media = item.media.clone().or_abort(404)?;
    let streams = media["streams"].as_array_mut().or_abort(404)?;
    let at = streams.iter().position(|s| s["index"] == index && s["type"] == "Subtitle").or_abort(404)?;
    if streams[at]["uploaded"] != true {
        return Err(laravel::abort(400));
    }
    let removed = streams.remove(at);
    let disk = storage::disk("local")?;
    for path in [removed["path"].as_str().map(str::to_owned)].into_iter().flatten().chain(["vtt", "srt", "ass"].map(|f| format!("subtitles/{}-{index}.{f}", item.id.simple()))) {
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    update!(item { media: Some(media) }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /videos/{id}/{source}/subtitles/{index}/subtitles.m3u8`: the whole WebVTT track as one segment.
pub async fn playlist(Params((id, _, index)): Params<(String, String, u32)>, request: Request) -> laravel::Result<Response> {
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let streams = item.media.as_ref().and_then(|m| m["streams"].as_array()).or_abort(404)?;
    streams.iter().find(|s: &&Value| s["type"] == "Subtitle" && s["index"] == index).or_abort(404)?;
    let runtime = item.runtime_seconds.unwrap_or(0).max(1);
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let out = format!("#EXTM3U\n#EXT-X-TARGETDURATION:{runtime}\n#EXT-X-VERSION:3\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:{runtime},\n0/stream.vtt{query}\n#EXT-X-ENDLIST\n");
    Ok(out.with_header("content-type", "application/x-mpegURL"))
}
