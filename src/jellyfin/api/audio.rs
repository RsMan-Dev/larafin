//! Audio tracks: the file as stored, a transcode when the client cannot read it, and HLS segments of the track.

use laravel::config::Section;
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::storage;

use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::jellyfin::{media, resources};
use crate::jellyfin::access::playable;
use crate::models::{Item, User};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Universal {
    #[serde(default)]
    container: String,
    transcoding_container: Option<String>,
    #[serde(default)]
    transcoding_protocol: String,
}

/// `GET /audio/{id}/universal`: the file as stored when its container is in `Container`, else HLS when
/// `TranscodingProtocol` is `hls`, else a transcode in `TranscodingContainer` (mp3 unless aac or opus).
pub async fn universal(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Universal>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Audio>> {
    let item = playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    // Jellyfin's ArgumentException for an item without media sources is a 400.
    if !item.has_media_sources() {
        return Err(laravel::abort(400));
    }
    let container = container(&item);
    if !container.is_empty() && resources::csv(&q.container).iter().any(|entry| listed(entry, container, item.codec("Audio"))) {
        return file_response(&item).map(Into::into);
    }
    if q.transcoding_protocol == "hls" {
        let query = request.uri().query().unwrap_or_default();
        return Ok(Redirect::to(format!("/audio/{id}/main.m3u8?{query}")).into_response().into());
    }
    let format = match q.transcoding_container.as_deref() {
        Some(c @ ("aac" | "opus")) => c,
        _ => "mp3",
    };
    let bytes = hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, format, None).await?;
    Ok(bytes.with_header("content-type", mime(format)).into())
}

/// `GET /audio/{id}/stream[.{container}]`: the file as stored, with byte ranges for seeking.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<UseApi<Response, media::Audio>> {
    file_response(&playable(&user, resources::parse_id(&id).or_abort(404)?).await?).map(Into::into)
}

/// `GET /audio/{id}/stream.{container}`: the container in the path is only a hint for players.
pub async fn stream_as(user: Authenticated<User>, Params((id, _)): Params<(String, String)>) -> laravel::Result<UseApi<Response, media::Audio>> {
    stream(user, Params(id)).await
}

/// `GET /audio/{id}/hls1/{playlist}/{n}.{container}`: one segment of the track.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, file)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    let (n, format) = file.rsplit_once('.').or_abort(404)?;
    part(&user, &id, n, format, &transcoding.ffmpeg).await.map(Into::into)
}

/// `GET /audio/{id}/hls/{n}/stream.{container}`: the older layout, each segment as `stream.aac` or `stream.mp3`.
pub async fn legacy_segment(Authenticated(user): Authenticated<User>, Params((id, n, format)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    part(&user, &id, &n, &format, &transcoding.ffmpeg).await.map(Into::into)
}

async fn part(user: &User, id: &str, n: &str, format: &str, ffmpeg: &str) -> laravel::Result<Response> {
    let n: u32 = n.parse().ok().or_abort(404)?;
    let item = playable(user, resources::parse_id(id).or_abort(404)?).await?;
    Ok(hls::audio_segment(ffmpeg, &item.local_path()?, item.id, n, format).await?.with_header("content-type", mime(format)))
}

fn container(item: &Item) -> &str {
    item.media_data().and_then(|m| m.container.as_deref()).unwrap_or_default()
}

/// One `Container` entry: `mp3`, or `webm|opus` for a container with the codec after the bar.
fn listed(entry: &str, container: &str, codec: &str) -> bool {
    match entry.split_once('|') {
        Some((c, k)) => c.eq_ignore_ascii_case(container) && k.eq_ignore_ascii_case(codec),
        None => entry.eq_ignore_ascii_case(container),
    }
}

fn file_response(item: &Item) -> laravel::Result<Response> {
    let path = item.path.as_deref().or_abort(404)?;
    Ok(storage::disk("media")?.response(path)?.content_type(mime(container(item))).into_response())
}

/// The content type of a container, or of the segments (`ts`) and transcodes (`mp3`, `aac`, `opus`).
fn mime(container: &str) -> &'static str {
    match container {
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "mp4" => "audio/mp4",
        "ts" => "video/mp2t",
        _ => "application/octet-stream",
    }
}
