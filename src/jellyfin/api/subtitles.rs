//! Subtitles added by hand (`POST /videos/{id}/subtitles`), their removal, and the HLS wrapper of a text track.

use laravel::validation::Valid;
use base64::Engine;
use laravel::http::NoContent;
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::storage;
use crate::jellyfin::{media, resources};
use crate::models::{Item, MediaStream, User};
use crate::policies::AdminPolicy;

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_subtitles, ()).await?;
    Item::query().with(Item::media).filter(Item::id.eq(resources::parse_id(id).or_abort(404)?)).first().await?.or_abort(404)
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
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
pub async fn upload(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Valid(input): Valid<Upload>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let format = input.format.to_ascii_lowercase();
    if !["srt", "vtt", "ass", "ssa", "sub"].contains(&format.as_str()) {
        return Err(laravel::abort(400));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(input.data.trim()).ok().or_abort(400)?;
    let mut media = item.media_data().cloned().unwrap_or_default();
    let index = media.streams.iter().filter_map(|s| s.index).max().map_or(0, |i| i + 1);
    let path = format!("subtitles/uploaded/{}-{index}.{format}", item.id.simple());
    storage::disk("local")?.put(&path, bytes).await?;
    media.streams.push(MediaStream { index: Some(index), kind: "Subtitle".into(), codec: Some(format), language: Some(input.language),
        is_forced: input.is_forced, is_hearing_impaired: Some(input.is_hearing_impaired), is_external: true, uploaded: true, path: Some(path), ..Default::default() });
    item.save_media(media).await?;
    Ok(NoContent)
}

/// `DELETE /videos/{id}/subtitles/{index}`: only tracks added here; files beside the video are the library's.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params((id, index)): Params<(String, i64)>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let mut media = item.media_data().cloned().or_abort(404)?;
    let at = media.streams.iter().position(|s| s.index == Some(index) && s.kind == "Subtitle").or_abort(404)?;
    if !media.streams[at].uploaded {
        return Err(laravel::abort(400));
    }
    let removed = media.streams.remove(at);
    let disk = storage::disk("local")?;
    for path in removed.path.into_iter().chain(["vtt", "srt", "ass"].map(|f| format!("subtitles/{}-{index}.{f}", item.id.simple()))) {
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    item.save_media(media).await?;
    Ok(NoContent)
}

/// `GET /videos/{id}/{source}/subtitles/{index}/subtitles.m3u8`: the whole WebVTT track as one segment.
pub async fn playlist(Params((id, _, index)): Params<(String, String, u32)>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = Item::query().with(Item::media).filter(Item::id.eq(resources::parse_id(&id).or_abort(404)?)).first().await?.or_abort(404)?;
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(i64::from(index))).or_abort(404)?;
    let runtime = item.runtime_seconds.unwrap_or(0).max(1);
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let out = format!("#EXTM3U\n#EXT-X-TARGETDURATION:{runtime}\n#EXT-X-VERSION:3\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:{runtime},\n0/stream.vtt{query}\n#EXT-X-ENDLIST\n");
    Ok(out.with_header("content-type", "application/x-mpegURL").into())
}

/// A video the caller may manage subtitles for; any other item is not found, as Jellyfin's `GetItemById<Video>`.
async fn video(user: &User, id: &str) -> laravel::Result<Item> {
    let item = editable(user, id).await?;
    matches!(item.kind.as_str(), "Movie" | "Episode" | "Video" | "MusicVideo" | "Trailer").then_some(item).or_abort(404)
}

/// `GET /items/{id}/remote_search/subtitles/{language}`: no subtitle provider ships with Jellyfin, so nothing is found.
pub async fn search_remote(Authenticated(user): Authenticated<User>, Params((id, _)): Params<(String, String)>) -> laravel::Result<Json<Vec<String>>> {
    video(&user, &id).await?;
    Ok(Json(vec![]))
}

/// `POST /items/{id}/remote_search/subtitles/{subtitle}`: Jellyfin logs the missing provider and answers 204.
pub async fn download_remote(Authenticated(user): Authenticated<User>, Params((id, _)): Params<(String, String)>) -> laravel::Result<NoContent> {
    video(&user, &id).await?;
    Ok(NoContent)
}

/// `GET /providers/subtitles/subtitles/{subtitle}`: no provider can serve the id.
pub async fn remote_file(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage_subtitles, ()).await?;
    Err(laravel::abort(404))
}
