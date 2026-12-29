//! Subtitles added by hand (`POST /videos/{id}/subtitles`), their removal, and the HLS wrapper of a text track.

use laravel::validation::Valid;
use base64::Engine;
use laravel::http::NoContent;
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::storage;
use crate::jellyfin::{media, resources};
use crate::extensions::{self, calls};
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
    keep(&mut item, input.language, format, input.is_forced, input.is_hearing_impaired, bytes).await?;
    Ok(NoContent)
}

/// Stores a subtitle file beside the item's other added tracks and lists it as an external stream.
pub(crate) async fn keep(item: &mut Item, language: String, format: String, forced: bool, hearing_impaired: bool, bytes: Vec<u8>) -> laravel::Result<()> {
    let mut media = item.media_data().cloned().unwrap_or_default();
    let index = media.streams.iter().filter_map(|s| s.index).max().map_or(0, |i| i + 1);
    let path = format!("subtitles/uploaded/{}-{index}.{format}", item.id.simple());
    storage::disk("local")?.put(&path, bytes).await?;
    media.streams.push(MediaStream { index: Some(index), kind: "Subtitle".into(), codec: Some(format), language: Some(language),
        is_forced: forced, is_hearing_impaired: Some(hearing_impaired), is_external: true, uploaded: true, path: Some(path), ..Default::default() });
    item.save_media(media).await
}

/// `DELETE /videos/{id}/subtitles/{index}`: only tracks added here; files beside the video are the library's.
/// Admins only, as Jellyfin's `RequiresElevation`; an unknown index is a 204 with no effect.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params((id, index)): Params<(String, i64)>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = editable(&user, &id).await?;
    let mut media = item.media_data().cloned().or_abort(404)?;
    let Some(at) = media.streams.iter().position(|s| s.index == Some(index) && s.kind == "Subtitle") else { return Ok(NoContent) };
    if !media.streams[at].uploaded {
        return Err(laravel::abort(400));
    }
    let removed = media.streams.remove(at);
    let disk = storage::disk("local")?;
    if let Some(path) = removed.path && disk.exists(&path).await? {
        disk.delete(&path).await?;
    }
    item.save_media(media).await?;
    Ok(NoContent)
}

/// `GET /videos/{id}/{source}/subtitles/{index}/subtitles.m3u8`: the whole WebVTT track as one segment.
pub async fn playlist(Authenticated(user): Authenticated<User>, Params((id, _, index)): Params<(String, String, u32)>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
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

/// Jellyfin's `RemoteSubtitleInfo`.
#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteSubtitle {
    #[serde(rename = "ThreeLetterISOLanguageName")]
    language: String,
    id: String,
    provider_name: String,
    name: String,
    format: String,
    hearing_impaired: bool,
    forced: bool,
}

/// An extension's subtitle id, with the extension it came from, as one opaque path segment.
fn remote_id(extension: &str, id: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{extension}\n{id}"))
}

fn parse_remote_id(id: &str) -> Option<(String, String)> {
    let text = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(id).ok()?).ok()?;
    text.split_once('\n').map(|(e, i)| (e.to_owned(), i.to_owned()))
}

/// `GET /items/{id}/remote_search/subtitles/{language}`: what the extensions with the `subtitles` hook find.
pub async fn search_remote(Authenticated(user): Authenticated<User>, Params((id, language)): Params<(String, String)>) -> laravel::Result<Json<Vec<RemoteSubtitle>>> {
    let item = video(&user, &id).await?;
    let found = calls::search_subtitles(&item, &language).await?;
    Ok(Json(found.into_iter().map(|(extension, s)| RemoteSubtitle {
        id: remote_id(&extension, &s.id), provider_name: extensions::get(&extension).map_or(extension, |e| e.manifest.name.clone()),
        name: s.name, format: s.format, language: s.language, hearing_impaired: s.hearing_impaired, forced: false,
    }).collect()))
}

/// `POST /items/{id}/remote_search/subtitles/{subtitle}`: downloads the file and adds it as an external track.
pub async fn download_remote(Authenticated(user): Authenticated<User>, Params((id, subtitle)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let mut item = video(&user, &id).await?;
    let (extension, id) = parse_remote_id(&subtitle).or_abort(404)?;
    // As Jellyfin: a failed download is logged and still answers 204.
    match calls::fetch_subtitle(&extension, &id).await {
        Some(file) => keep(&mut item, file.language, file.format.to_ascii_lowercase(), false, false, file.data).await?,
        None => tracing::warn!(item = %item.id, "subtitle download failed"),
    }
    Ok(NoContent)
}

/// `GET /providers/subtitles/subtitles/{subtitle}`: the file itself, without adding it.
pub async fn remote_file(Authenticated(user): Authenticated<User>, Params(subtitle): Params<String>) -> laravel::Result<UseApi<Response, media::Text>> {
    user.authorize(AdminPolicy::manage_subtitles, ()).await?;
    let (extension, id) = parse_remote_id(&subtitle).or_abort(404)?;
    let file = calls::fetch_subtitle(&extension, &id).await.or_abort(404)?;
    Ok(file.data.with_header("content-type", "text/plain; charset=utf-8").into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_remote_id_reads_back() {
        let id = super::remote_id("opensubtitles", "12_34\nx");
        assert_eq!(super::parse_remote_id(&id), Some(("opensubtitles".into(), "12_34\nx".into())));
        assert_eq!(super::parse_remote_id("@@"), None);
    }
}
