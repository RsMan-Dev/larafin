//! Audio tracks: the file as stored, a transcode when the client cannot read it, and HLS segments of the track.

use laravel::config::Section;
use larafin_openapi::UseApi;
use laravel::prelude::*;
use laravel::storage;

use larafin_settings::Transcoding;
use crate::hls;
use crate::jellyfin::api::playback::{direct_playable, shaped};
use crate::jellyfin::auth;
use crate::jellyfin::device_profile::{self as dp, DeviceProfile, DirectPlayProfile};
use crate::jellyfin::stream_decision::{HLS_AUDIO_MP4, HLS_AUDIO_TS};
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
    max_audio_channels: Option<i64>,
    max_audio_sample_rate: Option<i64>,
    max_audio_bit_depth: Option<i64>,
    max_streaming_bitrate: Option<i64>,
}

/// `GET /audio/{id}/universal`: the file as stored when `Container` takes it (see `as_stored`), else HLS when
/// `TranscodingProtocol` is `hls`, else a transcode in `TranscodingContainer` (mp3 unless aac or opus).
pub async fn universal(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Universal>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Audio>> {
    let item = playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    // Jellyfin's ArgumentException for an item without media sources is a 400.
    if !item.has_media_sources() {
        return Err(laravel::abort(400));
    }
    if let Some(output) = as_stored(&item, &q) {
        // Under HLS the file is served as it is; a direct stream into another container is a copy into it.
        if q.transcoding_protocol == "hls" || output.eq_ignore_ascii_case(container(&item)) {
            return file_response(&item, mime(&output)).map(Into::into);
        }
        let options = hls::AudioOptions { copy: true, ..input_options(&item) };
        let bytes = hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, &output, None, &options).await?;
        return Ok(bytes.with_header("content-type", mime(&output)).into());
    }
    if q.transcoding_protocol == "hls" {
        // As Jellyfin: the audio master playlist, whose variant is `main.m3u8` with the same query.
        let output = shaped(&request, &user, hls::Output { max_audio_channels: q.max_audio_channels, audio_sample_rate: q.max_audio_sample_rate, audio_bit_rate: q.max_streaming_bitrate, ..Default::default() }).await?;
        let token = auth::token(&request, false).unwrap_or_default();
        let remote = !crate::jellyfin::access::local(request.ip()).await?;
        let body = hls::master_playlist(&item, &output, request.uri().query().unwrap_or_default(), &token, &resources::culture(&request).await?, remote).await?;
        return Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into());
    }
    let format = q.transcoding_container.as_deref().unwrap_or("mp3");
    let options = hls::AudioOptions { max_channels: q.max_audio_channels, bit_rate: q.max_streaming_bitrate, sample_rate: q.max_audio_sample_rate, ..input_options(&item) };
    let bytes = hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, format, None, &options).await?;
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
            let bytes = hls::encode_audio(ffmpeg, &item.local_path()?, wanted, None, &input_options(&item)).await?;
            Ok(bytes.with_header("content-type", mime(wanted)).into())
        }
        _ => file_response(&item, mime(container(&item))).map(Into::into),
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
    Ok(hls::audio_segment(ffmpeg, &item.local_path()?, item.id, n, format, &input_options(&item)).await?.with_header("content-type", mime(format)))
}

/// The options every transcode of the item shares: its first audio stream's channels, which the channel and bit rate limits follow.
fn input_options(item: &Item) -> hls::AudioOptions {
    let input_channels = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Audio")).and_then(|s| s.channels);
    hls::AudioOptions { input_channels, ..Default::default() }
}

/// Jellyfin's universal decision for the file as stored: a direct play (container and codec listed, the limits met), or
/// a direct stream (only the codec listed, and under HLS a codec its segments carry). Over the bit rate limit, nothing is stored as is.
fn as_stored(item: &Item, q: &Universal) -> Option<String> {
    let media = item.media_data()?;
    // Jellyfin's default MaxStreamingBitrate is 8 Mbit/s, and a bit rate unknown counts as 40 Mbit/s.
    let max = q.max_streaming_bitrate.unwrap_or(8_000_000);
    if max > 0 && resources::container_bitrate(item, media).unwrap_or(40_000_000) > max {
        return None;
    }
    let profile = DeviceProfile { direct_play_profiles: Some(direct_play_profiles(&q.container)), ..Default::default() };
    let container = media.container.as_deref().unwrap_or_default();
    let audio = media.streams.iter().find(|s| s.kind == "Audio" && s.is_default).or_else(|| media.streams.iter().find(|s| s.kind == "Audio"));
    if direct_playable(Some(&profile), item) {
        // The limits are codec conditions, which Jellyfin applies only to a file whose container the query names whole.
        let over = |limit: Option<i64>, value: Option<i64>| matches!((limit, value), (Some(m), Some(v)) if v > m);
        let limited = dp::contains_container(Some(&q.container), Some(container)) && audio.is_some_and(|a| {
            over(q.max_audio_channels, a.channels) || over(q.max_audio_sample_rate, a.sample_rate) || over(q.max_audio_bit_depth, a.bit_depth)
        });
        return (!limited).then(|| container.to_owned());
    }
    let codec = audio.and_then(|a| a.codec.as_deref())?;
    let same = |value: &Option<String>| value.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(codec));
    let streamed = profile.direct_play_profiles.iter().flatten().find(|p| p.kind == "Audio" && !p.supports_container(Some(container)) && (same(&p.audio_codec) || same(&p.container)))?;
    if q.transcoding_protocol != "hls" {
        return Some(streamed.container.clone().unwrap_or_else(|| container.to_owned()));
    }
    // Under HLS the remux is `ts`, or `mp4` when the profile or the query asks for it, and each carries its own codecs.
    let remux = match streamed.container.as_deref() {
        Some(c @ ("ts" | "mp4")) => c,
        _ => q.transcoding_container.as_deref().unwrap_or("ts"),
    };
    let codecs: &[&str] = if remux == "mp4" { &HLS_AUDIO_MP4 } else { &HLS_AUDIO_TS };
    codecs.contains(&codec).then(|| remux.to_owned())
}

/// The query's `Container` entries as Jellyfin's direct play profiles: `container|codec,codec`.
fn direct_play_profiles(containers: &str) -> Vec<DirectPlayProfile> {
    larafin_media_source::csv(containers)
        .iter()
        .map(|entry| {
            let mut parts = entry.split('|').filter(|p| !p.is_empty());
            let container = parts.next().map(str::to_owned);
            let codecs = parts.collect::<Vec<_>>().join(",");
            DirectPlayProfile { kind: "Audio".into(), container, audio_codec: (!codecs.is_empty()).then_some(codecs), ..Default::default() }
        })
        .collect()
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

fn file_response(item: &Item, content_type: &str) -> laravel::Result<Response> {
    let path = item.path.as_deref().or_abort(404)?;
    Ok(storage::disk("media")?.response(path)?.content_type(content_type).into_response())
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
