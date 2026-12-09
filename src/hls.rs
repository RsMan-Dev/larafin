//! Video as HLS for players that cannot read the file: a VOD playlist, each segment made by ffmpeg on request, the video
//! copied between key frames when the client takes it as stored, else encoded as Jellyfin's `EncodingHelper` asks.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use laravel::cache;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage::{self, Disk};
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;
use sha2::{Digest, Sha256};

use self::job::Made;
use crate::config::transcoding::Transcoding;
use crate::jellyfin::media_stream::video_color_range;
use crate::jellyfin::resources::TEXT_SUBTITLE_CODECS;
use crate::models::{Item, MediaStream};

mod args;
mod cues;
mod hardware;
pub mod job;
mod master;
mod subtitles;
mod vtt;

pub use master::master_playlist;
pub use subtitles::{subtitles, track as subtitle_track};
pub(crate) use subtitles::Gone;

/// `StreamState.SegmentLength` when the video is encoded, and for audio alone; a copied video is cut every six seconds.
pub const SEGMENT_SECONDS: u32 = 3;

const HARDWARE_FAILED: &str = "hls.hardware-failed";
/// A cached segment is read back whole: 3 s of a copied 4K remux pass the 8 MiB of `Disk::get`.
const CACHED_SEGMENT_LIMIT: u64 = 512 * 1024 * 1024;

/// Containers ffmpeg seeks by an index to the asked key frame; in MPEG-TS it lands further, so that video is encoded.
const COPY_CONTAINERS: [&str; 5] = ["mkv", "mp4", "m4v", "mov", "webm"];

/// What a Jellyfin HLS URL asks for, by Jellyfin's names; a missing `Allow*StreamCopy` allows the copy.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Clone, Default)]
pub struct Output {
    pub audio_stream_index: Option<i64>,
    pub subtitle_stream_index: Option<i64>,
    pub subtitle_method: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub allow_video_stream_copy: Option<bool>,
    pub allow_audio_stream_copy: Option<bool>,
    pub audio_channels: Option<i64>,
    pub max_audio_channels: Option<i64>,
    pub transcoding_max_audio_channels: Option<i64>,
    pub max_width: Option<i64>,
    pub max_height: Option<i64>,
    pub video_bit_rate: Option<i64>,
    pub audio_bit_rate: Option<i64>,
    pub audio_sample_rate: Option<i64>,
    pub segment_container: Option<String>,
    pub segment_length: Option<u32>,
    pub max_framerate: Option<f64>,
    pub framerate: Option<f64>,
    pub enable_subtitles_in_manifest: Option<bool>,
    pub enable_adaptive_bitrate_streaming: Option<bool>,
    /// The ranges the client shows per codec ("SDR,HDR10,HLG"), as Jellyfin's clients name them; none sent allows every range.
    #[serde(rename = "hevc-rangetype")]
    pub hevc_range_type: Option<String>,
    #[serde(rename = "av1-rangetype")]
    pub av1_range_type: Option<String>,
    #[serde(rename = "vp9-rangetype")]
    pub vp9_range_type: Option<String>,
    /// The codec limits a device profile set (`h264-profile=high,main`, `hevc-level=153`): a source above them is encoded.
    #[serde(rename = "h264-profile")]
    pub h264_profile: Option<String>,
    #[serde(rename = "hevc-profile")]
    pub hevc_profile: Option<String>,
    #[serde(rename = "av1-profile")]
    pub av1_profile: Option<String>,
    #[serde(rename = "h264-level")]
    pub h264_level: Option<String>,
    #[serde(rename = "hevc-level")]
    pub hevc_level: Option<String>,
    #[serde(rename = "av1-level")]
    pub av1_level: Option<String>,
    #[serde(rename = "h264-videobitdepth")]
    pub h264_video_bit_depth: Option<String>,
    #[serde(rename = "hevc-videobitdepth")]
    pub hevc_video_bit_depth: Option<String>,
    #[serde(rename = "av1-videobitdepth")]
    pub av1_video_bit_depth: Option<String>,
    /// `{codec}-deinterlace=true`: the client shows no interlaced frames, such a source is encoded.
    #[serde(rename = "h264-deinterlace")]
    pub h264_deinterlace: Option<String>,
    #[serde(rename = "hevc-deinterlace")]
    pub hevc_deinterlace: Option<String>,
    pub de_interlace: Option<bool>,
    /// The play session the URL names: its transcoded runs are kept and stopped by it.
    pub play_session_id: Option<String>,
    /// The device of the request's session, the other owner a run is stopped by.
    pub device_id: Option<String>,
    /// The user may not transcode video: copied when the source has one, whatever the client asked.
    #[serde(skip)]
    pub force_copy: bool,
}

/// The ffmpeg settings an `Output` comes to for one file; its `Debug` form names the cached segments.
#[derive(Debug)]
struct Plan {
    copy_video: bool,
    hevc: bool,
    fmp4: bool,
    /// The wanted length of a segment, in milliseconds.
    segment_ms: i64,
    /// `MaxWidth` and `MaxHeight` once `ResolutionNormalizer` fitted them to the bitrate.
    width: Option<i64>,
    height: Option<i64>,
    video_bitrate: Option<i64>,
    video: hardware::Video,
    /// The subtitle track drawn on the video, and its rank among the file's subtitle tracks.
    burn: Option<(MediaStream, usize)>,
    audio: Option<MediaStream>,
    audio_map: String,
    /// The audio encoder, none when the track is copied.
    audio_codec: Option<&'static str>,
    channels: Option<i64>,
    audio_bitrate: Option<i64>,
    sample_rate: Option<i64>,
    /// `ActualOutputAudioCodec`: the source codec when copied.
    audio_out: String,
    /// `GetAudioBitrateParam`, even when the track is copied, for the master playlist's BANDWIDTH.
    audio_param: i64,
    /// The source video's frame rate, which the key frames of a continuous run are counted on.
    fps: Option<f64>,
}

/// One segment: its span on the file's timeline, where ffmpeg seeks for it, and for a copied video its count of packets.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Cut {
    start: f64,
    end: f64,
    seek: f64,
    packets: usize,
}

/// Jellyfin's `CanStreamCopyVideo` and `CanStreamCopyAudio`, then the encoder settings of `EncodingHelper`.
fn plan(item: &Item, o: &Output, options: &hardware::Options) -> Plan {
    let media = item.media_data();
    let streams = media.map_or(&[][..], |m| m.streams.as_slice());
    let find = |kind: &str, index: Option<i64>| {
        streams
            .iter()
            .find(|s| s.kind == kind && index.is_none_or(|i| s.index == Some(i)))
    };
    let list = |codecs: &Option<String>, default: &str| -> Vec<String> {
        codecs
            .as_deref()
            .unwrap_or(default)
            .split(',')
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| !c.is_empty())
            .collect()
    };
    let (mut videos, mut audios) = (list(&o.video_codec, "h264"), list(&o.audio_codec, "aac"));
    // ShiftVideoCodecsIfNeeded: codecs the server may not encode go last, still copied when the source has them.
    shift(&mut videos, |c| {
        (matches!(c, "hevc" | "h265") && !options.allow_hevc_encoding) || (c == "av1" && !options.allow_av1_encoding)
    });
    // Without a SubtitleMethod, as `playback_info` writes the URL: image tracks are drawn, text ones are sent apart.
    let burn = o
        .subtitle_stream_index
        .and_then(|i| find("Subtitle", Some(i)))
        .filter(|s| {
            o.subtitle_method
                .as_deref()
                .map_or(!text(s), |m| m.eq_ignore_ascii_case("encode"))
        })
        .map(|s| {
            let mut track = s.clone();
            // The overlay maps the file's own track; a drawn text track keeps its API index for `rank`.
            if !track.is_external {
                track.index = track.index.map(|i| crate::models::file_index(streams, i));
            }
            (
                track,
                streams
                    .iter()
                    .filter(|t| t.kind == "Subtitle" && !t.is_external && t.index < s.index)
                    .count(),
            )
        });
    let container = media.and_then(|m| m.container.as_deref()).unwrap_or_default();
    let video = find("Video", None);
    let within = |max: Option<i64>, value: Option<i64>| max.is_none_or(|max| value.is_some_and(|v| v <= max));
    // shortcut: frame rate and reference frame conditions are not read, as long as no client sends them.
    let copy_video = (o.force_copy && video.is_some())
        || (o.allow_video_stream_copy != Some(false)
            && burn.is_none()
            && COPY_CONTAINERS.contains(&container)
            && video.is_some_and(|v| {
                videos.iter().any(|c| v.codec.as_deref() == Some(c))
                    && within_codec_limits(o, v)
                    && shows_range(o, v)
                    && within(o.max_width, v.width)
                    && within(o.max_height, v.height)
                    && within(o.video_bit_rate, v.bit_rate)
            }));
    let hevc = if copy_video {
        video.and_then(|v| v.codec.as_deref()) == Some("hevc")
    } else {
        matches!(videos.first().map(String::as_str), Some("hevc" | "h265"))
    };
    let video_bitrate = o
        .video_bit_rate
        .filter(|_| !copy_video)
        .map(|asked| video_bitrate(asked, video, hevc));
    let (width, height) = match video_bitrate {
        // StreamingHelpers: a bitrate no lower than the source's keeps its size when none was asked.
        _ if o.max_width.is_none()
            && o.max_height.is_none()
            && o.video_bit_rate
                .zip(video.and_then(|v| v.bit_rate))
                .is_some_and(|(a, s)| a >= s) =>
        {
            video.map_or((None, None), |v| (v.width, v.height))
        }
        // shortcut: Jellyfin also normalizes a missing VideoBitRate as 0 bit/s, down to 416 pixels; larafin keeps the size.
        Some(rate) => normalize(
            video.and_then(|v| v.bit_rate),
            rate,
            scale_bitrate(rate, Some(if hevc { "hevc" } else { "h264" }), "h264"),
            o.max_width,
            o.max_height,
            o.max_framerate.or(o.framerate),
        ),
        None => (o.max_width, o.max_height),
    };
    let audio = find("Audio", o.audio_stream_index).or_else(|| find("Audio", None));
    // ShiftAudioCodecsIfNeeded: HLS cannot carry DTS or TrueHD, and 2-channel AC-3 seldom plays.
    let surround = audio.map_or(6, |a| a.channels.unwrap_or(6)) >= 6;
    shift(&mut audios, |c| {
        if surround {
            matches!(c, "dts" | "truehd")
        } else {
            matches!(c, "ac3" | "eac3")
        }
    });
    let audio_map = audio
        .and_then(|a| a.index)
        // -1 is how clients say the file has no audio.
        .or(o.audio_stream_index.filter(|i| *i >= 0))
        .map_or("0:a:0?".to_owned(), |i| {
            format!("0:{}", crate::models::file_index(streams, i))
        });
    let asked = o
        .max_audio_channels
        .or(o.audio_channels)
        .or(o.transcoding_max_audio_channels);
    // The master playlist writes `AudioCodec=copy` once it knows the track is copied.
    let copy_audio = o.allow_audio_stream_copy != Some(false)
        && audio.is_some_and(|a| {
            audios.first().is_some_and(|c| c == "copy")
                || (audios.iter().any(|c| a.codec.as_deref() == Some(c))
                    && within(asked, a.channels)
                    && o.audio_bit_rate.is_none_or(|b| a.bit_rate.is_none_or(|s| s <= b))
                    && o.audio_sample_rate
                        .is_none_or(|r| a.sample_rate.is_some_and(|s| s > 0 && s <= r)))
        });
    let codec = audios.first().map_or("aac", String::as_str);
    let encoder = match codec {
        "mp3" => "libmp3lame",
        "opus" => "libopus",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "flac" => "flac",
        _ => "aac",
    };
    let input = audio.and_then(|a| a.channels);
    let cap = match encoder {
        "libmp3lame" => 2,
        "ac3" | "eac3" => 6,
        _ => 8,
    };
    let channels = match (input, asked) {
        (Some(i), Some(a)) => Some(i.min(a)),
        (i, a) => i.or(a),
    };
    // Layouts HLS players handle: 3 and 4 channels go down to stereo, 5 and 7 up to 5.1 and 7.1.
    let channels = channels
        .map(|c| c.min(cap).min(o.transcoding_max_audio_channels.unwrap_or(c)))
        .map(|c| match c {
            3 | 4 => 2,
            5 => 6,
            7 => 8,
            c => c,
        });
    let audio_bitrate = Some(audio_bitrate(
        o.audio_bit_rate,
        input.unwrap_or(0),
        channels.unwrap_or(0),
    ));
    let audio_out = if copy_audio {
        audio.and_then(|a| a.codec.clone()).unwrap_or_default()
    } else {
        codec.to_owned()
    };
    let audio_param = if ["alac", "ape", "flac", "mlp", "truehd", "wavpack"].contains(&audio_out.as_str()) {
        audio.and_then(|a| a.bit_rate).unwrap_or(0)
    } else {
        audio_bitrate.unwrap_or(0)
    };
    let (audio_codec, channels, audio_bitrate, sample_rate) = if copy_audio {
        (None, None, None, None)
    } else {
        (Some(encoder), channels, audio_bitrate, o.audio_sample_rate)
    };
    let fmp4 = o
        .segment_container
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case("mp4"));
    let segment = match (video, o.segment_length) {
        (None, _) => SEGMENT_SECONDS,
        (_, Some(asked)) => asked,
        _ if copy_video => 6,
        _ => SEGMENT_SECONDS,
    };
    let mut segment_ms = i64::from(segment) * 1000;
    // As DynamicHlsController: an encoded fractional frame rate (23.976) stretches the segments to whole frames.
    if let Some(fps) = o
        .max_framerate
        .or(o.framerate)
        .filter(|f| !copy_video && *f > 0.0 && (f - (f + 0.001).floor()).abs() > 0.001)
    {
        segment_ms = (segment_ms as f64 * (fps.ceil() / fps)).ceil() as i64;
    }
    Plan {
        copy_video,
        hevc,
        fmp4,
        segment_ms,
        width,
        height,
        video_bitrate,
        video: hardware::Video::software(hevc),
        burn,
        audio: audio.cloned(),
        audio_map,
        audio_codec,
        channels,
        audio_bitrate,
        sample_rate,
        audio_out,
        audio_param,
        fps: video.and_then(|v| v.real_frame_rate.or(v.average_frame_rate)),
    }
}

/// Jellyfin's `Shift*CodecsIfNeeded`: the first codecs that are `moved` go to the end, unless all of them are.
/// `VideoRangeType` condition: a client that lists its ranges for the codec gets the copy only of one it shows;
/// a Dolby Vision stream with a fallback layer plays as that layer.
fn shows_range(o: &Output, v: &MediaStream) -> bool {
    let listed = match v.codec.as_deref() {
        Some("hevc" | "h265") => &o.hevc_range_type,
        Some("av1") => &o.av1_range_type,
        Some("vp9") => &o.vp9_range_type,
        _ => return true,
    };
    let Some(listed) = listed.as_deref() else { return true };
    let range = video_color_range(v).1;
    let fallback = range.strip_prefix("DOVIWith");
    // HDR10+ plays as HDR10 on a screen without the dynamic metadata, as Jellyfin's CanStreamCopyVideo allows.
    let static_layer = matches!(range, "HDR10Plus" | "DOVIWithHDR10Plus").then_some("HDR10");
    listed
        .split([',', '|'])
        .map(str::trim)
        .any(|r| r.eq_ignore_ascii_case(range) || [fallback, static_layer].into_iter().flatten().any(|f| r.eq_ignore_ascii_case(f)))
}

/// Jellyfin's profile order per codec (`GetVideoProfileScore`): a source profile ranked above the asked one is not copied.
const PROFILE_RANKS: [(&str, &[&str]); 3] = [
    ("h264", &["constrainedbaseline", "baseline", "extended", "main", "high", "progressivehigh", "constrainedhigh", "high10"]),
    ("hevc", &["main", "main10"]),
    ("av1", &["main", "high", "professional"]),
];

/// The profile, level, bit depth and interlacing checks of Jellyfin's `CanStreamCopyVideo`, from the `{codec}-*` options.
fn within_codec_limits(o: &Output, v: &MediaStream) -> bool {
    let codec = match v.codec.as_deref() {
        Some("h265") => "hevc",
        Some(c) => c,
        None => return false,
    };
    let (profile, level, depth, deinterlace) = match codec {
        "h264" => (&o.h264_profile, &o.h264_level, &o.h264_video_bit_depth, &o.h264_deinterlace),
        "hevc" => (&o.hevc_profile, &o.hevc_level, &o.hevc_video_bit_depth, &o.hevc_deinterlace),
        "av1" => (&o.av1_profile, &o.av1_level, &o.av1_video_bit_depth, &None),
        _ => (&None, &None, &None, &None),
    };
    let squash = |p: &str| p.replace(' ', "").to_ascii_lowercase();
    let rank = |p: &str| PROFILE_RANKS.iter().find(|(c, _)| *c == codec).and_then(|(_, ranks)| ranks.iter().position(|r| *r == squash(p)));
    let asked: Vec<String> = profile.as_deref().unwrap_or_default().split([',', '|']).map(squash).filter(|p| !p.is_empty()).collect();
    let profile_ok = match (asked.first(), v.profile.as_deref().filter(|p| !p.is_empty())) {
        (Some(first), Some(source)) if !asked.contains(&squash(source)) => rank(source).is_some_and(|s| rank(first).is_some_and(|f| s <= f)),
        _ => true,
    };
    let number = |text: &Option<String>| text.as_deref().and_then(|t| t.trim().parse::<f64>().ok());
    let level_ok = number(level).is_none_or(|max| v.level.is_none_or(|l| l <= max));
    let depth_ok = number(depth).is_none_or(|max| v.bit_depth.is_none_or(|d| d as f64 <= max));
    let deinterlaced = o.de_interlace == Some(true) || deinterlace.as_deref().is_some_and(|d| d.eq_ignore_ascii_case("true"));
    profile_ok && level_ok && depth_ok && !(v.is_interlaced == Some(true) && deinterlaced)
}

fn shift(codecs: &mut [String], moved: impl Fn(&str) -> bool) {
    if codecs.len() < 2 || codecs.iter().all(|c| moved(c)) {
        return;
    }
    while moved(&codecs[0]) {
        codecs.rotate_left(1);
    }
}

fn text(stream: &MediaStream) -> bool {
    TEXT_SUBTITLE_CODECS.contains(&stream.codec.as_deref().unwrap_or_default())
}

/// `GetVideoBitrateParamValue`: no more than the source gives, scaled up for 8-bit output of a deeper source, low
/// rates and less efficient codecs, at most 400 Mbit/s.
fn video_bitrate(asked: i64, source: Option<&MediaStream>, hevc: bool) -> i64 {
    let mut bitrate = asked;
    if let Some(rate) = source.and_then(|s| s.bit_rate) {
        bitrate = bitrate.min(match rate {
            ..=2_000_000 => rate * 5 / 2,
            ..=3_000_000 => rate * 2,
            _ => rate,
        });
    }
    // GetBitDepthCompensatedBitrate: 10-bit video holds more for its rate than the 8-bit it becomes.
    if let Some(rate) = source
        .filter(|s| s.bit_depth.is_none_or(|d| d > 8))
        .and_then(|s| s.bit_rate)
    {
        let factor = match rate {
            ..=4_000_000 => 1.5,
            ..=8_000_000 => 1.2,
            ..=12_000_000 => 1.1,
            _ => 1.05,
        };
        bitrate = (bitrate as f64 * factor).round_ties_even() as i64;
    }
    let out = if hevc { "hevc" } else { "h264" };
    scale_bitrate(bitrate, source.and_then(|s| s.codec.as_deref()), out)
        .min(asked)
        .min(400_000_000)
}

/// `EncodingHelper.ScaleBitrate`: the rate `output` needs to match `bitrate` in `input`, more for low rates.
fn scale_bitrate(bitrate: i64, input: Option<&str>, output: &str) -> i64 {
    let factor = |codec: Option<&str>| -> f64 {
        match codec {
            Some("hevc" | "h265" | "vp9") => 0.6,
            Some("av1") => 0.5,
            _ => 1.0,
        }
    };
    let scale = (factor(Some(output)) / factor(input)).max(1.0);
    let scale = match bitrate {
        ..=500_000 => scale.max(4.0),
        ..=1_000_000 => scale.max(3.0),
        ..=2_000_000 => scale.max(2.5),
        ..=3_000_000 => scale.max(2.0),
        30_000_000.. => 1.0,
        _ => scale,
    };
    (bitrate as f64 * scale).round_ties_even() as i64
}

/// `ResolutionNormalizer.Normalize`: the widest size the bitrate, as h264 at 30 fps, serves well.
fn normalize(
    input: Option<i64>,
    output: i64,
    h264: i64,
    max_width: Option<i64>,
    max_height: Option<i64>,
    fps: Option<f64>,
) -> (Option<i64>, Option<i64>) {
    if input.is_some_and(|i| output >= i) && (max_width.is_some() || max_height.is_some()) {
        return (max_width, max_height);
    }
    let fps = fps.unwrap_or(30.0) as f32;
    let scale = if fps <= 30.0 {
        30.0 / fps
    } else {
        1.0 / (fps / 30.0).sqrt()
    };
    let reference = (h264 as f32 * scale).round_ties_even() as i64;
    const SIZES: [(i64, i64); 8] = [
        (416, 365_000),
        (640, 730_000),
        (768, 1_100_000),
        (960, 3_000_000),
        (1280, 6_000_000),
        (1920, 13_500_000),
        (2560, 28_000_000),
        (3840, 50_000_000),
    ];
    let Some(&(width, _)) = SIZES.iter().find(|(_, max)| reference <= *max) else {
        return (max_width, max_height);
    };
    let width = width.min(max_width.unwrap_or(width));
    (Some(width), max_height.filter(|_| max_width == Some(width)))
}

/// `GetAudioBitrateParam`: 640k from 5.1 up, else 128k a channel, never above what was asked.
fn audio_bitrate(asked: Option<i64>, input: i64, output: i64) -> i64 {
    let asked = asked.unwrap_or(i64::MAX);
    match (input, output) {
        (6.., 6.. | 0) => 640_000.min(asked),
        (1.., 1..) => (output * 128_000).min(asked),
        (1.., _) => (input * 128_000).min(asked),
        _ => 384_000.min(asked),
    }
}

/// Segments of `runtime` seconds cut every `length` seconds, for an encoded video.
fn equal_cuts(runtime: f64, length: f64) -> Vec<Cut> {
    // A tail under half a second joins the segment before: encoded apart, it would hold no video frame and stall the end.
    let count = ((runtime - 0.5) / length).ceil().max(1.0) as usize;
    (0..count)
        .map(|n| (n, n as f64 * length))
        .map(|(n, start)| Cut {
            start,
            end: if n + 1 == count { runtime } else { start + length }.max(start + 0.1),
            seek: start,
            packets: 0,
        })
        .collect()
}

/// Jellyfin's `DynamicHlsPlaylistGenerator.ComputeSegments`: a cut at the first key frame past each `length` seconds.
/// `probe` holds ffprobe's `packet,pts,flags` lines in decoding order, then `format,start,duration`.
fn keyframe_cuts(probe: &str, length: f64) -> Vec<Cut> {
    let (mut keys, mut packets, mut start, mut duration): (Vec<(f64, usize)>, usize, f64, f64) =
        (Vec::new(), 0, 0.0, 0.0);
    for line in probe.lines() {
        match line.split(',').collect::<Vec<_>>()[..] {
            ["packet", pts, flags, ..] => {
                if let (true, Ok(pts)) = (flags.contains('K'), pts.parse::<f64>()) {
                    keys.push((pts, packets));
                }
                packets += 1;
            }
            ["format", s, d, ..] => (start, duration) = (s.parse().unwrap_or(0.0), d.parse().unwrap_or(0.0)),
            _ => {}
        }
    }
    let keys: Vec<(f64, usize)> = keys.into_iter().map(|(pts, packet)| (pts - start, packet)).collect();
    split(&keys, packets, duration, length)
}

/// Segments of a video lasting `duration` seconds cut at its first key frame past each `length` seconds: `keys` holds
/// the times of its key frames and their rank among its `packets` packets, all 0 when unknown.
fn split(keys: &[(f64, usize)], packets: usize, duration: f64, length: f64) -> Vec<Cut> {
    let mut bounds = vec![(0.0, 0)];
    let mut wanted = length;
    for &(pts, packet) in keys {
        if pts >= wanted {
            bounds.push((pts, packet));
            wanted += length;
        }
    }
    bounds.push((duration.max(bounds[bounds.len() - 1].0), packets));
    bounds
        .windows(2)
        .enumerate()
        .map(|(n, pair)| {
            let ((from, first), (end, last)) = (pair[0], pair[1]);
            let next = keys.iter().map(|k| k.0).find(|&t| t > from).unwrap_or(end);
            // ffmpeg lands on the key frame at or before the time asked: between it and the next, as Jellyfin's +0.5 s.
            let seek = if n == 0 {
                0.0
            } else {
                from + (0.75 * (next - from)).min(0.5)
            };
            Cut {
                start: from,
                end,
                seek,
                packets: last - first,
            }
        })
        .collect()
}

/// The runtime in seconds, exact when the probe kept its ticks.
fn runtime_of(ticks: Option<i64>, seconds: Option<i32>) -> Option<f64> {
    ticks.map(|t| t as f64 / 1e7).or(seconds.map(f64::from))
}

/// The segments of `item`, for a copied video on its key frames: from a Matroska file's index, else read once by ffprobe
/// and kept with the file's size and date.
async fn cuts(ffprobe: &str, item: &Item, plan: &Plan) -> laravel::Result<Vec<Cut>> {
    if !plan.copy_video {
        // The exact runtime in ticks: 30.021 s ends on a 3.021 s segment, 30.6 s on a 0.6 s one.
        return Ok(equal_cuts(
            runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).or_abort(404)?,
            plan.segment_ms as f64 / 1000.0,
        ));
    }
    let file = item.local_path()?;
    if let Some(keys) = cues::keyframes(&file) {
        // The packet counts the index lacks are read for each segment as it is made (`cues::packets`).
        let (start, duration) = cues::span(ffprobe, &file).await?;
        let keys: Vec<(f64, usize)> = keys.into_iter().map(|t| (t - start, 0)).collect();
        return Ok(split(&keys, 0, duration, plan.segment_ms as f64 / 1000.0));
    }
    let key = keyframes(ffprobe, item).await?;
    Ok(keyframe_cuts(
        &String::from_utf8_lossy(&storage::disk("local")?.get_with_limit(&key, CACHED_SEGMENT_LIMIT).await?),
        plan.segment_ms as f64 / 1000.0,
    ))
}

/// Whether `file`'s key frames come from its Matroska index, read at each play: nothing to probe ahead.
pub(crate) fn indexed(file: &Path) -> bool {
    cues::keyframes(file).is_some()
}

/// Reads the key frames of `item`'s file with ffprobe once per file size and date; returns their cache key.
pub(crate) async fn keyframes(ffprobe: &str, item: &Item) -> laravel::Result<String> {
    let file = item.local_path()?;
    let key = format!("hls-cache/{}/keyframes-{}.csv", item.id.simple(), stamp(&file));
    let mut args: Vec<OsString> = [
        ffprobe,
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,flags:format=start_time,duration",
        "-of",
        "csv",
    ]
    .map(OsString::from)
    .into();
    args.push(file.into());
    // Reading every packet of a large file outlasts the request timeout: the probe runs on its own, once per file, so
    // the request the timeout dropped leaves it cached for the player's next try.
    let probing = MAKING.lock().unwrap().entry(key.clone()).or_default().clone();
    let cached = key.clone();
    laravel::task::spawn(async move {
        let _probing = probing.lock().await;
        let cache = storage::disk("local")?;
        if !cache.exists(&cached).await? {
            let probe = Process::new(args).timeout(10.minutes()).run().await?;
            cache.put(&cached, probe.ensure_successful()?.output_bytes().to_vec()).await?;
        }
        Ok::<(), laravel::Error>(())
    })
    .await??;
    Ok(key)
}

fn stamp(file: &Path) -> String {
    let meta = std::fs::metadata(file).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!(
        "{}-{}",
        meta.map_or(0, |m| m.len()),
        modified.map_or(0, |d| d.as_secs())
    )
}

/// The VOD playlist of `item` for `output`, as Jellyfin writes it; `url(n, extension)` names segment `n`, -1 the fMP4 header.
pub async fn playlist(
    ffprobe: &str,
    item: &Item,
    output: &Output,
    url: impl Fn(i64, &str) -> String,
) -> laravel::Result<String> {
    let plan = plan(item, output, &hardware::options().await?);
    let cuts = cuts(ffprobe, item, &plan).await?;
    let (ext, version) = if plan.fmp4 { ("mp4", 7) } else { ("ts", 3) };
    let target = cuts.iter().map(|c| c.end - c.start).fold(0.0, f64::max).ceil();
    let mut out = format!(
        "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-VERSION:{version}\n#EXT-X-TARGETDURATION:{target}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    if plan.fmp4 {
        out += &format!("#EXT-X-MAP:URI=\"{}\"\n", url(-1, ext));
    }
    for (n, cut) in cuts.iter().enumerate() {
        out += &format!("#EXTINF:{:.6}, nodesc\n{}\n", cut.end - cut.start, url(n as i64, ext));
    }
    Ok(out + "#EXT-X-ENDLIST\n")
}

/// The keys of the segments being made: one asking for a segment under way waits for it instead of running ffmpeg again.
static MAKING: LazyLock<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

/// Segment `n` of `item` for `output` (-1: the fMP4 header) and its content type, from the cache, else made: a copied
/// video by one ffmpeg run per segment, a transcoded one by the run of its stream that gets there (`job::segment`).
pub async fn segment(
    transcoding: &Transcoding,
    item: &Item,
    n: i64,
    output: &Output,
) -> laravel::Result<(Vec<u8>, &'static str)> {
    let options = hardware::options().await?;
    let mut plan = plan(item, output, &options);
    let memory = cache::store("memory")?;
    let source = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    if !plan.copy_video {
        let caps = hardware::caps(&transcoding.ffmpeg).await?;
        let failed = memory.has(HARDWARE_FAILED).await?;
        plan.video = hardware::Video::choose(&options, &caps, source, plan.hevc, plan.burn.is_some(), failed);
    }
    let file = item.local_path()?;
    let (ext, mime) = if plan.fmp4 {
        ("mp4", "video/mp4")
    } else {
        ("ts", "video/mp2t")
    };
    let cache = storage::disk("local")?;
    let key = |plan: &Plan, n: i64| format!("{}/{n}.{ext}", shape(item, plan, &file));
    let making = MAKING.lock().unwrap().entry(key(&plan, n)).or_default().clone();
    let _making = making.lock().await;
    if options.enable_segment_deletion && n >= 0 {
        let length = plan.segment_ms as f64 / 1000.0;
        prune(&cache, &shape(item, &plan, &file), n, length, options.segment_keep_seconds).await?;
    }
    if cache.exists(&key(&plan, n)).await? {
        MAKING.lock().unwrap().remove(&key(&plan, n));
        return Ok((
            cache
                .get_with_limit(&key(&plan, n), CACHED_SEGMENT_LIMIT)
                .await?
                .to_vec(),
            mime,
        ));
    }
    let cuts = cuts(&transcoding.ffprobe, item, &plan).await?;
    let mut cut = *cuts
        .get(usize::try_from(n.max(0)).unwrap_or_default())
        .filter(|_| n >= 0 || plan.fmp4)
        .or_abort(404)?;
    if !plan.copy_video {
        let mut made = transcode(transcoding, item, &plan, &cuts, n, output).await?;
        if let (Made::Failed(error), true) = (&made, plan.video.hardware()) {
            // Not in Jellyfin: after a hardware failure, encode in software for an hour.
            // shortcut: an fMP4 header sent from the hardware encoder is not resent; a player that rejects the mix reloads.
            tracing::warn!(encoder = %plan.video.encoder, error = %error, "hardware encoding failed");
            memory.put(HARDWARE_FAILED, true, 1.hours()).await?;
            let caps = hardware::caps(&transcoding.ffmpeg).await?;
            plan.video = hardware::Video::choose(
                &hardware::options().await?,
                &caps,
                source,
                plan.hevc,
                plan.burn.is_some(),
                true,
            );
            made = transcode(transcoding, item, &plan, &cuts, n, output).await?;
        }
        let bytes = match made {
            Made::Segment(bytes) => bytes,
            Made::Failed(error) => return Err(laravel::Error::msg(error)),
            Made::Stopped => return Err(laravel::abort(503)),
        };
        cache.put(&key(&plan, n), bytes.clone()).await?;
        purge(&cache).await?;
        MAKING.lock().unwrap().remove(&key(&plan, n));
        return Ok((bytes, mime));
    }
    if cut.packets == 0 {
        cut.packets = cues::packets(&transcoding.ffprobe, &file, &cut).await?;
    }
    let run = Process::new(args::command(&transcoding.ffmpeg, &file, &plan, &cut)?)
        .timeout(2.minutes())
        .run()
        .await?;
    let bytes = run.ensure_successful()?.output_bytes().to_vec();
    // Each run writes its own fMP4 header, the same for every segment of one plan: kept as segment -1.
    let (header, body) = if plan.fmp4 {
        let at = moof(&bytes).or_abort(500)?;
        (Some(bytes[..at].to_vec()), bytes[at..].to_vec())
    } else {
        (None, bytes)
    };
    cache.put(&key(&plan, n.max(0)), body.clone()).await?;
    if let Some(header) = &header {
        cache.put(&key(&plan, -1), header.clone()).await?;
    }
    purge(&cache).await?;
    MAKING.lock().unwrap().remove(&key(&plan, n));
    Ok((if n < 0 { header.unwrap_or_default() } else { body }, mime))
}

/// Segment `n` of a transcoded `plan`: from the run of its stream that gets there, else from a new run (`job::segment`).
async fn transcode(
    transcoding: &Transcoding,
    item: &Item,
    plan: &Plan,
    cuts: &[Cut],
    n: i64,
    output: &Output,
) -> laravel::Result<job::Made> {
    let file = item.local_path()?;
    let options = hardware::options().await?;
    let runtime =
        runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).unwrap_or_default();
    // TranscodingThrottler: a run of five minutes or more pauses while it is ahead of the player.
    let throttle =
        (options.enable_throttling && runtime >= 300.0).then(|| options.throttle_delay_seconds.max(60) as f64);
    let owner = job::Owner {
        device: output.device_id.clone(),
        session: output.play_session_id.clone(),
    };
    let ext = if plan.fmp4 { "mp4" } else { "ts" };
    let length = plan.segment_ms as f64 / 1000.0;
    job::segment(
        Path::new(&transcoding.transcode_dir),
        &shape(item, plan, &file),
        ext,
        owner,
        n,
        length,
        throttle,
        |files, from| args::continuous(&transcoding.ffmpeg, &file, plan, cuts, from, files),
    )
    .await
}

/// What ffmpeg writes for a plan: bumped when its arguments change the segments, so that a cache made before is not served.
/// 2: no chapter track. 3: picture subtitles stretched to the video.
const SEGMENT_FORMAT: u32 = 3;

/// The cache directory of the segments of `item` made with `plan`: hashed from the plan, the segment format and the file's size and date.
fn shape(item: &Item, plan: &Plan, file: &Path) -> String {
    let digest = Sha256::digest(format!("{SEGMENT_FORMAT}{plan:?}{}", stamp(file)));
    format!("hls-cache/{}/{}", item.id.simple(), hex::encode(&digest[..8]))
}

/// Where the first `moof` box starts: what comes before is the fMP4 header.
fn moof(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(head) = bytes.get(at..at + 8) {
        if &head[4..] == b"moof" {
            return Some(at);
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        at += Some(size).filter(|&s| s >= 8)?;
    }
    None
}

/// Audio of `file` as `format` (ts, aac, mp3 or opus), stereo, video dropped: segment `segment` of the timeline when
/// given, else the whole file. Not cached here.
pub async fn encode_audio(ffmpeg: &str, file: &Path, format: &str, segment: Option<u32>) -> laravel::Result<Vec<u8>> {
    let (codec, muxer) = match format {
        "ts" => ("aac", "mpegts"),
        "aac" => ("aac", "adts"),
        "mp3" => ("libmp3lame", "mp3"),
        "opus" => ("libopus", "ogg"),
        _ => return Err(laravel::abort(404)),
    };
    let mut args: Vec<String> = vec![ffmpeg.into(), "-nostdin".into(), "-v".into(), "error".into()];
    let start = segment.map(|n| (n * SEGMENT_SECONDS).to_string());
    if let Some(start) = &start {
        args.extend(["-ss".into(), start.clone()]);
    }
    args.extend(["-i".into(), file.display().to_string()]);
    if let Some(start) = &start {
        args.extend([
            "-t".into(),
            SEGMENT_SECONDS.to_string(),
            "-output_ts_offset".into(),
            start.clone(),
        ]);
    }
    args.extend(["-vn", "-c:a", codec, "-ac", "2", "-b:a", "160k", "-f", muxer, "pipe:1"].map(str::to_owned));
    Ok(Process::new(args)
        .timeout(10.minutes())
        .run()
        .await?
        .ensure_successful()?
        .output_bytes()
        .to_vec())
}

/// Segment `n` of the audio of `file` as `format` (see `encode_audio`), kept under `hls-cache/` with the video segments.
pub async fn audio_segment(ffmpeg: &str, file: &Path, item: Uuid, n: u32, format: &str) -> laravel::Result<Vec<u8>> {
    let cache = storage::disk("local")?;
    let key = format!("hls-cache/{}/audio-{SEGMENT_SECONDS}s/{n}.{format}", item.simple());
    if cache.exists(&key).await? {
        return Ok(cache.get_with_limit(&key, CACHED_SEGMENT_LIMIT).await?.to_vec());
    }
    let bytes = encode_audio(ffmpeg, file, format, Some(n)).await?;
    cache.put(&key, bytes.clone()).await?;
    purge(&cache).await?;
    Ok(bytes)
}

/// Drops the oldest cached files while `hls-cache/` is over `hls_cache_max_bytes`; runs at most once a minute.
async fn purge(cache: &Disk) -> laravel::Result<()> {
    if !cache::add("hls:purge", true, 1.minutes()).await? {
        return Ok(());
    }
    let max = laravel::config().section::<Transcoding>().hls_cache_max_bytes;
    let paths: Vec<String> = cache.all_files("hls-cache").try_collect().await?;
    let mut entries = Vec::new();
    let mut total = 0;
    for path in paths {
        let size = cache.size(&path).await?;
        total += size;
        entries.push((cache.last_modified(&path).await?, size, path));
    }
    entries.sort();
    for (_, size, path) in entries {
        if total <= max {
            break;
        }
        cache.delete(&path).await?;
        total -= size;
    }
    Ok(())
}

/// Deletes the segments of `dir` the player will not seek back to (EnableSegmentDeletion).
async fn prune(
    cache: &Disk,
    dir: &str,
    requested: i64,
    segment_seconds: f64,
    keep_seconds: i64,
) -> laravel::Result<()> {
    let paths: Vec<String> = cache.all_files(dir).try_collect().await?;
    let index = |path: &String| Path::new(path).file_stem()?.to_str()?.parse::<i64>().ok();
    let existing: Vec<i64> = paths.iter().filter_map(index).collect();
    for n in stale_segments(requested, segment_seconds, keep_seconds, &existing) {
        for path in paths.iter().filter(|path| index(path) == Some(n)) {
            drop(cache.delete(path).await);
        }
    }
    Ok(())
}

/// The indexes of `existing` more than `keep_seconds` before segment `requested`; the fMP4 header (-1) is never one.
fn stale_segments(requested: i64, segment_seconds: f64, keep_seconds: i64, existing: &[i64]) -> Vec<i64> {
    let keep = if keep_seconds <= 0 { 720 } else { keep_seconds };
    let floor = requested as f64 - keep as f64 / segment_seconds;
    existing.iter().copied().filter(|&n| n >= 0 && (n as f64) < floor).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn hdr_is_copied_only_to_a_client_showing_its_range() {
        let v = super::MediaStream {
            kind: "Video".into(),
            codec: Some("hevc".into()),
            bit_depth: Some(10),
            color_transfer: Some("smpte2084".into()),
            ..Default::default()
        };
        let asked = |r: Option<&str>| super::Output { hevc_range_type: r.map(String::from), ..Default::default() };
        assert!(super::shows_range(&asked(Some("SDR,HDR10,HLG")), &v));
        assert!(!super::shows_range(&asked(Some("SDR")), &v));
        assert!(super::shows_range(&asked(None), &v));
        let plus = super::MediaStream { hdr10_plus_present_flag: Some(true), ..v };
        assert!(super::shows_range(&asked(Some("SDR,HDR10")), &plus), "HDR10+ plays as HDR10");
    }

    #[test]
    fn a_source_beyond_the_asked_codec_limits_is_encoded() {
        let high10 = super::MediaStream { codec: Some("h264".into()), profile: Some("High 10".into()), level: Some(51.0), bit_depth: Some(10), ..Default::default() };
        let asked = |profile: &str, level: &str| super::Output { h264_profile: Some(profile.into()), h264_level: Some(level.into()), ..Default::default() };
        assert!(!super::within_codec_limits(&asked("high,main,baseline", "52"), &high10));
        assert!(super::within_codec_limits(&asked("high,main,high10", "52"), &high10));
        assert!(!super::within_codec_limits(&asked("high 10", "42"), &high10));
        assert!(super::within_codec_limits(&super::Output::default(), &high10));
        let interlaced = super::MediaStream { is_interlaced: Some(true), ..high10 };
        let deinterlace = super::Output { h264_deinterlace: Some("true".into()), ..Default::default() };
        assert!(!super::within_codec_limits(&deinterlace, &interlaced));
    }

    #[test]
    fn stale_segments_keep_720_seconds_behind_the_asked_one() {
        let existing: Vec<i64> = (-1..200).collect();
        let stale = super::stale_segments(200, 6.0, 720, &existing);
        assert_eq!(stale, (0..80).collect::<Vec<i64>>());
        assert_eq!(super::stale_segments(200, 6.0, 0, &existing), stale);
        assert!(super::stale_segments(10, 6.0, 720, &existing).is_empty());
    }

    #[test]
    fn codecs_the_server_may_not_encode_go_last() {
        let mut codecs: Vec<String> = ["hevc", "av1", "h264"].map(String::from).into();
        super::shift(&mut codecs, |c| c == "hevc" || c == "av1");
        assert_eq!(codecs, ["h264", "hevc", "av1"]);
        let mut only = vec!["hevc".to_owned()];
        super::shift(&mut only, |c| c == "hevc");
        assert_eq!(only, ["hevc"]);
    }

    #[test]
    fn equal_cuts_cover_the_runtime() {
        let cuts = super::equal_cuts(7.5, 3.0);
        assert_eq!((cuts.len(), cuts[2].start, cuts[2].end), (3, 6.0, 7.5));
    }

    #[test]
    fn a_tail_under_half_a_second_joins_the_last_segment() {
        let runtime = super::runtime_of(Some(300_210_000), Some(30)).unwrap();
        let cuts = super::equal_cuts(runtime, 3.0);
        assert_eq!(
            (runtime, cuts.len(), cuts[9].end, super::runtime_of(None, Some(30))),
            (30.021, 10, 30.021, Some(30.0))
        );
        let cuts = super::equal_cuts(30.6, 3.0);
        assert_eq!(
            (cuts.len(), cuts[9].end, cuts[10].start, cuts[10].end),
            (11, 30.0, 30.0, 30.6)
        );
        assert_eq!(super::subtitles::muxer_of("subrip"), Some("srt"));
    }

    #[test]
    fn ssa_and_pgs_urls_map_to_their_muxers() {
        assert_eq!(
            (
                super::subtitles::muxer_of("ssa"),
                super::subtitles::muxer_of("sup"),
                super::subtitles::muxer_of("xyz")
            ),
            (Some("ass"), Some("sup"), None)
        );
    }

    #[test]
    fn keyframe_cuts_fall_on_the_first_key_frame_past_each_six_seconds() {
        let probe = "packet,0.0,K__\npacket,3.0,___\npacket,7.0,K__\npacket,9.0,___\npacket,13.0,K_\npacket,14.0,K__\nformat,0.0,16.0\n";
        let cuts = super::keyframe_cuts(probe, 6.0);
        let spans: Vec<_> = cuts.iter().map(|c| (c.start, c.end, c.packets)).collect();
        assert_eq!(spans, [(0.0, 7.0, 2), (7.0, 13.0, 2), (13.0, 16.0, 2)]);
        assert_eq!((cuts[0].seek, cuts[1].seek), (0.0, 7.5));
    }

    #[test]
    fn the_size_follows_the_bitrate_like_resolution_normalizer() {
        use super::{normalize, scale_bitrate};
        assert_eq!(
            normalize(
                Some(20_000_000),
                3_000_000,
                3_000_000,
                Some(1920),
                Some(1080),
                Some(23.976)
            ),
            (Some(1280), None)
        );
        assert_eq!(
            normalize(Some(2_000_000), 3_000_000, 3_000_000, Some(1920), Some(1080), None),
            (Some(1920), Some(1080))
        );
        assert_eq!(
            normalize(None, 1_000_000, 1_000_000, None, Some(720), None),
            (Some(768), None)
        );
        assert_eq!(
            normalize(None, 6_000_000, 6_000_000, Some(1280), Some(720), Some(60.0)),
            (Some(1280), Some(720))
        );
        assert_eq!(normalize(None, 60_000_000, 60_000_000, None, None, None), (None, None));
        assert_eq!(scale_bitrate(4_000_000, Some("hevc"), "h264"), 6_666_667);
        assert_eq!(scale_bitrate(400_000, Some("h264"), "hevc"), 1_600_000);
    }

    #[test]
    fn a_deeper_source_gets_more_bits_then_the_cap() {
        let source = crate::models::MediaStream {
            codec: Some("h264".into()),
            bit_rate: Some(6_000_000),
            bit_depth: Some(10),
            ..Default::default()
        };
        assert_eq!(super::video_bitrate(10_000_000, Some(&source), false), 7_200_000);
        let eight = crate::models::MediaStream {
            bit_depth: Some(8),
            ..source
        };
        assert_eq!(super::video_bitrate(10_000_000, Some(&eight), false), 6_000_000);
        assert_eq!(super::video_bitrate(900_000_000, None, false), 400_000_000);
    }

    #[test]
    fn moof_splits_the_fmp4_header() {
        let bytes = [
            &[0, 0, 0, 8][..],
            b"ftyp",
            &[0, 0, 0, 8],
            b"moov",
            &[0, 0, 0, 8],
            b"moof",
        ]
        .concat();
        assert_eq!(super::moof(&bytes), Some(16));
    }
}
