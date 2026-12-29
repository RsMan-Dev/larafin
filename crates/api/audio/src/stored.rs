use laravel::prelude::*;
use laravel::storage;

use larafin_db::Item;
use larafin_playback::direct_playable;
use larafin_stream_decision::{DeviceProfile, DirectPlayProfile, HLS_AUDIO_MP4, HLS_AUDIO_TS};

use crate::universal::Universal;

/// Jellyfin's universal decision for the file as stored: a direct play (container and codec listed, the limits met), or
/// a direct stream (only the codec listed, and under HLS a codec its segments carry). Over the bit rate limit, nothing is stored as is.
pub(crate) fn as_stored(item: &Item, q: &Universal) -> Option<String> {
    let media = item.media_data()?;
    // Jellyfin's default MaxStreamingBitrate is 8 Mbit/s, and a bit rate unknown counts as 40 Mbit/s.
    let max = q.max_streaming_bitrate.unwrap_or(8_000_000);
    if max > 0 && larafin_item_resources::container_bitrate(item, media).unwrap_or(40_000_000) > max {
        return None;
    }
    let profile = DeviceProfile { direct_play_profiles: Some(direct_play_profiles(&q.container)), ..Default::default() };
    let container = media.container.as_deref().unwrap_or_default();
    let audio = media.streams.iter().find(|s| s.kind == "Audio" && s.is_default).or_else(|| media.streams.iter().find(|s| s.kind == "Audio"));
    if direct_playable(Some(&profile), item) {
        // The limits are codec conditions, which Jellyfin applies only to a file whose container the query names whole.
        let over = |limit: Option<i64>, value: Option<i64>| matches!((limit, value), (Some(m), Some(v)) if v > m);
        let limited = larafin_stream_decision::contains_container(Some(&q.container), Some(container)) && audio.is_some_and(|a| {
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

pub(crate) fn container(item: &Item) -> &str {
    item.media_data().and_then(|m| m.container.as_deref()).unwrap_or_default()
}

/// One `Container` entry: `mp3`, or `webm|opus` for a container with the codec after the bar.
pub(crate) fn listed(entry: &str, container: &str, codec: &str) -> bool {
    match entry.split_once('|') {
        Some((c, k)) => c.eq_ignore_ascii_case(container) && k.eq_ignore_ascii_case(codec),
        None => entry.eq_ignore_ascii_case(container),
    }
}

pub(crate) fn file_response(item: &Item, content_type: &str) -> laravel::Result<Response> {
    let path = item.path.as_deref().or_abort(404)?;
    Ok(storage::disk("media")?.response(path)?.content_type(content_type).into_response())
}
