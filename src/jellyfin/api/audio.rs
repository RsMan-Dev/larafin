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
    let format = q.transcoding_container.as_deref().unwrap_or("mp3");
    let bytes = hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, format, None).await?;
    Ok(bytes.with_header("content-type", mime(format)).into())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    container: Option<String>,
    #[serde(rename = "static")]
    is_static: Option<bool>,
}

/// `GET /audio/{id}/stream`: the file as stored, with byte ranges for seeking, or a transcode in `Container`.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Stream>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    as_container(&user, &id, q.container.as_deref(), q.is_static.unwrap_or_default(), &transcoding.ffmpeg).await
}

/// `GET /audio/{id}/stream.{container}`: the container asked for in the path, as `stream` takes it from the query.
pub async fn stream_as(Authenticated(user): Authenticated<User>, Params((id, container)): Params<(String, String)>, Query(q): Query<Stream>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    as_container(&user, &id, Some(&container), q.is_static.unwrap_or_default(), &transcoding.ffmpeg).await
}

/// The file when it is already in `container` or `static` asks for it, else a transcode in `container`.
async fn as_container(user: &User, id: &str, asked: Option<&str>, is_static: bool, ffmpeg: &str) -> laravel::Result<UseApi<Response, media::Audio>> {
    let item = playable(user, resources::parse_id(id).or_abort(404)?).await?;
    match asked {
        // shortcut: only the container is honoured, not the codec, bit rate or channel options of AudioHelper; upgrade: port AudioHelper's decision.
        Some(wanted) if !is_static && !listed(wanted, container(&item), item.codec("Audio")) => {
            let bytes = hls::encode_audio(ffmpeg, &item.local_path()?, wanted, None).await?;
            Ok(bytes.with_header("content-type", mime(wanted)).into())
        }
        _ => file_response(&item).map(Into::into),
    }
}

/// `GET /audio/{id}/hls1/{playlist}/{n}.{container}`: one segment of the track.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, file)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    let (n, format) = file.rsplit_once('.').or_abort(404)?;
    part(&user, &id, n, format, &transcoding.ffmpeg).await.map(Into::into)
}

/// `GET /audio/{id}/hls/{n}/stream.{container}`: the older layout, each segment as `stream.aac` or `stream.mp3`.
pub async fn legacy_segment(Authenticated(user): Authenticated<User>, Params((id, n, format)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    // Jellyfin only routes stream.mp3 and stream.aac (HlsSegmentController.cs:55-56).
    if !matches!(format.as_str(), "mp3" | "aac") {
        return Err(laravel::abort(404));
    }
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
pub(crate) fn mime(container: &str) -> &'static str {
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
