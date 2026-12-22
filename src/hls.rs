//! Video as HLS for players that cannot read the file: a VOD playlist, each segment made by ffmpeg on request, the video
//! copied between key frames when the client takes it as stored, else encoded as Jellyfin's `EncodingHelper` asks.

use std::ffi::OsString;
use std::path::Path;
use std::sync::LazyLock;

use laravel::cache;
use crate::prelude::*;
use laravel::process::Process;
use laravel::storage;

use crate::models::TEXT_SUBTITLE_CODECS;
use crate::models::video_color_range;
use crate::models::{Item, Media, MediaStream};

pub mod abr;
mod args;
mod audio;
mod cues;
mod hardware;
pub mod job;
mod master;
pub mod network;
mod segment;
mod speed;
mod subtitles;
pub mod timing;
mod turn;
mod vtt;

pub use audio::{Options as AudioOptions, audio_segment, encode_audio};
pub use master::master_playlist;
pub use segment::{progressive, response as segment_response, segment};
pub(crate) use subtitles::Gone;
pub use subtitles::{subtitles, track as subtitle_track};

/// `StreamState.SegmentLength` when the video is encoded, and for audio alone; a copied video is cut every six seconds.
pub use larafin_abr::SEGMENT_SECONDS;

const HARDWARE_FAILED: &str = "hls.hardware-failed";
/// A cached segment is read back whole: 3 s of a copied 4K remux pass the 8 MiB of `Disk::get`.
const CACHED_SEGMENT_LIMIT: u64 = 512 * 1024 * 1024;

/// Containers ffmpeg seeks by an index to the asked key frame; in MPEG-TS it lands further, so that video is encoded.
const COPY_CONTAINERS: [&str; 5] = ["mkv", "mp4", "m4v", "mov", "webm"];

/// The video rate `capped_size` sizes to 1280 wide: below it the picture is under 720p.
const HD_VIDEO_RATE: i64 = 1_400_000;
/// Under 720p, stereo AAC, MP3 and Opus keep their format at 128 kbit/s.
const LOW_RATE_STEREO: i64 = 128_000;
/// Under 720p, stereo AC-3 and E-AC-3 keep their format at 192 kbit/s.
const LOW_RATE_AC3_STEREO: i64 = 192_000;
/// Under 720p, 3 to 6 channels keep their format at 256 kbit/s.
const LOW_RATE_SURROUND: i64 = 256_000;
/// Under 720p with a cap under `TIGHT_CAP`, 3 channels and more keep their format at 192 kbit/s: the picture needs the room.
const LOW_RATE_SURROUND_TIGHT: i64 = 192_000;
/// The cap under which the surround audio drops to `LOW_RATE_SURROUND_TIGHT`.
const TIGHT_CAP: i64 = 600_000;
/// The least picture a compressed audio leaves under a cap: 100 kbit/s.
const MIN_VIDEO: i64 = 100_000;
/// Under 720p, 7 or 8 channels of AAC keep their format at 320 kbit/s.
const LOW_RATE_AAC_7_1: i64 = 320_000;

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
    /// The size asked for: the output keeps the source's aspect from the one side given, as Jellyfin's `DrawingUtils.Resize`.
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// A source deeper than this is encoded, not copied.
    pub max_video_bit_depth: Option<i64>,
    #[serde(rename = "enableMpegtsM2TsMode")]
    pub enable_mpegts_m2ts_mode: Option<bool>,
    /// The video stream asked for, by its index in the file; the first video stream when none is.
    pub video_stream_index: Option<i64>,
    /// Jellyfin refuses a dynamic segment that starts past zero; the playlist ignores it.
    pub start_time_ticks: Option<i64>,
    /// Jellyfin's RequireAvc, RequireNonAnamorphic and MaxRefFrames: a source failing one is encoded, not copied.
    pub require_avc: Option<bool>,
    pub require_non_anamorphic: Option<bool>,
    pub max_ref_frames: Option<i64>,
    /// Segments a live playlist waits for before it is answered.
    pub min_segments: Option<i64>,
    /// The play session the URL names: its transcoded runs are kept and stopped by it.
    pub play_session_id: Option<String>,
    /// The device of the request's session, the other owner a run is stopped by.
    pub device_id: Option<String>,
    /// The user may not transcode video: copied when the source has one, whatever the client asked.
    #[serde(skip)]
    pub force_copy: bool,
}

/// The ffmpeg settings an `Output` comes to for one file; its `Debug` form names the cached segments.
#[derive(Debug, Clone)]
pub(super) struct Plan {
    copy_video: bool,
    /// Cut on the file's key frames: a copy, or the transcode that takes over a copy's playlist once the device is capped
    /// (`args::cut_run`), so that its segments start where the copy's did.
    keyed: bool,
    hevc: bool,
    fmp4: bool,
    /// `-mpegts_m2ts_mode 1`: the TS segments carry 2M2TS timestamps, asked by the client.
    m2ts: bool,
    /// The wanted length of a segment, in milliseconds.
    segment_ms: i64,
    /// `Width` and `Height` asked with the source's size known: the scale stretches to them.
    exact: bool,
    /// `MaxWidth` and `MaxHeight` once `ResolutionNormalizer` fitted them to the bitrate.
    width: Option<i64>,
    height: Option<i64>,
    video_bitrate: Option<i64>,
    video: hardware::Video,
    /// The subtitle track drawn on the video, and its rank among the file's subtitle tracks.
    burn: Option<(MediaStream, usize)>,
    audio: Option<MediaStream>,
    audio_map: String,
    /// The video stream as ffmpeg maps it, as Jellyfin's `GetMapArgs`: `0:{index}`.
    video_map: String,
    /// The audio encoder, none when the track is copied.
    audio_codec: Option<&'static str>,
    /// The AAC profile the encoder takes, `aac_he` or `aac_he_v2` for `libfdk_aac`: set only when an HE-AAC track is lowered.
    audio_profile: Option<&'static str>,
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
    /// How far past `start` the run's first packet really is (a Matroska file's first frame sits at 0.010 s): ffmpeg counts its cuts from it.
    lead: f64,
}

/// `planned`, under the device's limit (`network::limit`: the rung the ABR holds, else the stall cap). A rung is planned
/// exactly, above the URL's video rate too: a transcode at the rung's rate; a copy stays a copy while its rate fits. Under
/// a stall cap, the lower bitrate sizes the picture down with it, the least visible loss first. A copied H.264 video in
/// MPEG-TS above the limit turns into an H.264 transcode cut on the same key frames (`keyed`), so the playlist the player
/// holds stays right and the next segment already comes lighter. Any other copy, and an fMP4 stream, keeps its plan: the
/// player starts it again at the capped rate (`in_place`).
fn plan(item: &Item, o: &Output, options: &hardware::Options) -> Plan {
    let plan = planned(item, o, options);
    let Some(device) = o.device_id.as_deref() else {
        return plan;
    };
    let Some(cap) = network::limit(device) else {
        return plan;
    };
    // The ABR's rung: planned at exactly its rate, whether the URL asked more or less.
    let exact = network::rung(device).is_some();
    let video = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    if plan.fmp4 || video.is_none() || (plan.copy_video && o.force_copy) {
        return plan;
    }
    let (video_cap, _) = capped_share(&plan, cap);
    // A copy's video rate, when its probe kept none: the file's rate less the audio.
    let copied = || {
        let media = item.media_data()?;
        video.and_then(|v| v.bit_rate).or(crate::jellyfin::resources::container_bitrate(item, media).map(|b| b - plan.audio_param))
    };
    let current = if plan.copy_video { copied() } else { plan.video_bitrate };
    // A copy the rung carries stays; a transcode under a stall cap keeps the URL's rate when that is under the cap.
    if current.is_some_and(|v| v <= video_cap) && (plan.copy_video || !exact) {
        return plan;
    }
    if plan.copy_video && !in_place(item, &plan) {
        return plan;
    }
    let mut lowered = lowered_output(o, &plan, cap, exact);
    let mut lower = planned(item, &lowered, options);
    // The picture follows the video rate actually encoded (`rung_size`), not the planner's inflated scale.
    let source = video.and_then(|v| Some((v.width?, v.height?)));
    if o.width.is_none()
        && o.height.is_none()
        && let Some(source) = source
        && lower.video_bitrate.is_some()
    {
        // A size the rate permits is taken once it stood `network::held_size`'s 10 s: the picture keeps through a swing,
        // at every size, as the ladder announces it.
        let (w, h) = network::held_size(device, rung_size(o, source, &lower));
        // A rung's small step keeps the rate the transcode runs at, so its ffmpeg job is not restarted (`network::video_rate`).
        if exact {
            let rate = network::video_rate(device, video_cap, (w, h));
            if rate != video_cap {
                lowered.video_bit_rate = Some(rate);
                lower = planned(item, &lowered, options);
            }
        }
        lower.width = Some(w);
        lower.height = Some(h);
    }
    if let (true, Some(low)) = (capped_share(&plan, cap).1, low_audio(&plan, cap)) {
        lowered_encoder(&mut lower, low);
    }
    if plan.copy_video {
        lower.keyed = true;
        lower.segment_ms = plan.segment_ms;
    }
    if let Some(rate) = lower.video_bitrate {
        network::rate_changed(device, rate + lower.audio_param);
    }
    lower
}

/// The picture sizes the ABR can reach for `o`'s stream, ascending, each with the lowest total rate (bit/s, audio included, as
/// the rungs are) that produces it. A master playlist announces them all: a device opens its decoder at the sizes it is told
/// of, and fails on a larger one mid-stream. Empty when the stream is not adapted (`ceiling`). Planned as `plan` plans a cap,
/// without its `network` calls (the rung's held size and rate).
pub(super) fn ladder(item: &Item, o: &Output, options: &hardware::Options) -> Vec<(i64, (i64, i64))> {
    let base = planned(item, o, options);
    let Some(top) = ceiling(item, o, &base) else {
        return Vec::new();
    };
    let Some(source) = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"))
        .and_then(|v| v.width.zip(v.height))
    else {
        return Vec::new();
    };
    // Each rung up to the top, then the top itself: the client's max may sit between two rungs.
    let rates = (0..=larafin_abr::index_under(top))
        .map(larafin_abr::rate)
        .take_while(|rate| *rate <= top)
        .chain(std::iter::once(top));
    let mut steps: Vec<(i64, (i64, i64))> = Vec::new();
    for rate in rates {
        let plan = planned(item, &lowered_output(o, &base, rate, true), options);
        let size = rung_size(o, source, &plan);
        // The rates walk up, so the first one is the lowest that produces a size.
        if !steps.iter().any(|(_, known)| *known == size) {
            steps.push((rate, size));
        }
    }
    // The walk already yields ascending sizes; the sort keeps that order explicit for the master playlist's variants.
    steps.sort_by_key(|(_, (w, h))| w * h);
    steps
}

/// The picture size of a planned output `planned` of `o` from `source`: what its video rate sizes to (`capped_size`) when no
/// size is asked, else the planner's size clamped to the source. `plan` and `ladder` both take it, so the master playlist
/// announces exactly the sizes `plan` can produce.
fn rung_size(o: &Output, source: (i64, i64), planned: &Plan) -> (i64, i64) {
    let capped = match planned.video_bitrate {
        Some(video) if o.width.is_none() && o.height.is_none() => capped_size(video, Some(source), (o.max_width, o.max_height), o.max_framerate.or(o.framerate)),
        _ => None,
    };
    capped.unwrap_or_else(|| resize(source, (None, None), (planned.width, planned.height)))
}

/// The video rate a total `cap` leaves the video: the audio keeps its full rate (`full_audio_rate`), the video takes the rest,
/// but at least half.
fn capped_video_rate(plan: &Plan, cap: i64) -> i64 {
    video_share(full_audio_rate(plan), cap)
}

/// The rate the audio plays at in full: a copied track's source rate when it is known (a 5.1 copy may be 192 kbit/s, not
/// the 640 kbit/s `audio_param` gives any 5.1), else the planned `audio_param`.
fn full_audio_rate(plan: &Plan) -> i64 {
    plan.audio.as_ref().filter(|_| plan.audio_codec.is_none()).and_then(|a| a.bit_rate).filter(|b| *b > 0).unwrap_or(plan.audio_param)
}

/// The video rate `cap` leaves beside `audio` bit/s, at least half the cap.
fn video_share(audio: i64, cap: i64) -> i64 {
    (cap - audio).max(cap / 2)
}

/// Whether a track is re-encoded in its own codec, profile, channels and sample rate at a lower rate: AAC (LC or HE), AC-3 and
/// E-AC-3 up to 5.1, MP3 up to stereo. Any other track (TrueHD, DTS, FLAC, PCM, Opus, Atmos, more channels) is never copied when the
/// stream is transcoded: `planned_media` encodes it from the first segment, in a codec the client lists.
fn reproducible(track: &MediaStream) -> bool {
    let channels = track.channels.unwrap_or(6);
    // The other layouts are encoded in another one (`planned_media`).
    if !matches!(channels, 1 | 2 | 6 | 8) {
        return false;
    }
    match track.codec.as_deref() {
        Some("aac") => true,
        // ffmpeg encodes no Atmos: the player would see the format change at the first low rung.
        Some("ac3" | "eac3") => channels <= 6 && !track.profile.as_deref().is_some_and(|p| p.to_ascii_lowercase().contains("atmos")),
        Some("mp3") => channels <= 2,
        _ => false,
    }
}

/// The HE-AAC profile of a track, as ffmpeg's `libfdk_aac` names it; None for AAC-LC or another track.
fn he_profile(track: Option<&MediaStream>) -> Option<&'static str> {
    let profile = track?.profile.as_deref()?.to_ascii_uppercase();
    match (profile.contains("HE"), profile.contains("V2")) {
        (true, true) => Some("aac_he_v2"),
        (true, false) => Some("aac_he"),
        _ => None,
    }
}

/// The audio a picture under 720p keeps: the codec, channel count and sample rate it plays at full rate, at a lower bitrate.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LowAudio {
    codec: &'static str,
    channels: Option<i64>,
    sample_rate: Option<i64>,
    bitrate: i64,
    /// The HE-AAC profile of a copied HE-AAC track, which is encoded in it (`lowered_encoder`); None otherwise.
    profile: Option<&'static str>,
}

/// The audio a picture under 720p is compressed to under the total `cap`, in the format `plan` plays at full rate
/// (`plan.audio_out`). None when that format is not one of those below, when it holds more channels than its codec does, or
/// when its bitrate is not lower than the full rate: the audio then stays as it is at full rate.
fn low_audio(plan: &Plan, cap: i64) -> Option<LowAudio> {
    let codec: &'static str = match plan.audio_out.as_str() {
        "aac" => "aac",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "mp3" => "mp3",
        "opus" => "opus",
        _ => return None,
    };
    let source = plan.audio.as_ref();
    // jellyfin-ffmpeg's encoders make no HE-AAC (its libfdk_aac has none): a copied one stays copied, it is light already.
    if codec == "aac" && plan.audio_codec.is_none() && he_profile(source).is_some() {
        return None;
    }
    // A copied track keeps its source's layout; an encoded one keeps the layout planned for it.
    let channels = plan.channels.or(source.and_then(|a| a.channels))?;
    if channels < 1 || (matches!(codec, "ac3" | "eac3") && channels > 6) || (codec == "mp3" && channels > 2) {
        return None;
    }
    let bitrate = match (codec, channels) {
        ("ac3" | "eac3", ..=2) => LOW_RATE_AC3_STEREO,
        (_, ..=2) => LOW_RATE_STEREO,
        ("aac", 7..=8) if cap >= TIGHT_CAP => LOW_RATE_AAC_7_1,
        _ if cap < TIGHT_CAP => LOW_RATE_SURROUND_TIGHT,
        _ => LOW_RATE_SURROUND,
    };
    let full = full_audio_rate(plan);
    if full > 0 && bitrate >= full {
        return None;
    }
    let profile = if plan.audio_codec.is_none() && codec == "aac" { he_profile(source) } else { None };
    Some(LowAudio {
        codec,
        channels: Some(channels),
        sample_rate: plan.sample_rate.or(source.and_then(|a| a.sample_rate)),
        bitrate,
        profile,
    })
}

/// The video rate a total `cap` leaves, and whether the audio is compressed for it. The audio keeps its planned rate while the
/// picture that leaves is 720p or more (`HD_VIDEO_RATE`). Under 720p it drops to `low_audio`'s bitrate in the same format, and
/// the video takes the rest; a format `low_audio` cannot compress keeps its planned rate and the video takes the cap less it.
fn capped_share(plan: &Plan, cap: i64) -> (i64, bool) {
    let video = capped_video_rate(plan, cap);
    // Judged on the rate, as PlaybackInfo judges it (`stream_decision`): the table sizes 2.8-3 Mbit/s 960 wide, above 720p's.
    if video >= HD_VIDEO_RATE {
        return (video, false);
    }
    match low_audio(plan, cap) {
        // A compressed audio leaves the picture the rest of the cap, at least `MIN_VIDEO`: audio and picture fit the cap.
        Some(low) => ((cap - low.bitrate).max(MIN_VIDEO), true),
        None => (video, false),
    }
}

/// The Output a stream is planned as under a cap, at `cap` for the video (`capped_share`), exact for the ABR's rung. Under
/// 720p the audio keeps its codec, channels and sample rate, at a lower bitrate and never copied (`low_audio`). A copied
/// video becomes an H.264 transcode: the copy is not planned under a cap (`in_place`).
fn lowered_output(o: &Output, plan: &Plan, cap: i64, exact: bool) -> Output {
    let (video_cap, low) = capped_share(plan, cap);
    let mut lowered = Output {
        video_bit_rate: Some(if exact { video_cap } else { o.video_bit_rate.map_or(video_cap, |v| v.min(video_cap)) }),
        allow_video_stream_copy: Some(false),
        // The audio is kept as asked (`..o.clone()`) while the picture is 720p or more, or its format is not compressed.
        ..o.clone()
    };
    if let (true, Some(low)) = (low, low_audio(plan, cap)) {
        // Under 720p: the same codec, channel count and sample rate as at full rate, a lower bitrate, never copied.
        lowered.audio_codec = Some(low.codec.to_owned());
        lowered.audio_bit_rate = Some(low.bitrate);
        lowered.allow_audio_stream_copy = Some(false);
        lowered.max_audio_channels = low.channels;
        lowered.audio_channels = low.channels;
        if let Some(rate) = low.sample_rate {
            lowered.audio_sample_rate = Some(rate);
        }
    }
    if plan.copy_video {
        lowered.video_codec = Some("h264".to_owned());
    }
    lowered
}

/// The encoder of a planned stream under 720p: `libfdk_aac` in the HE-AAC profile for an HE-AAC track, so that it stays HE-AAC.
/// Other formats keep the encoder `planned` chose.
fn lowered_encoder(lower: &mut Plan, low: LowAudio) {
    if let Some(profile) = low.profile {
        lower.audio_codec = Some("libfdk_aac");
        lower.audio_profile = Some(profile);
    }
}

/// The total rate a device takes at most when it asked for no max of its own: the theoretical maximum players send. The URL's
/// rate may be a stall cap PlaybackInfo lowered, so it does not bound the ladder.
const DEFAULT_CLIENT_MAX: i64 = 50_000_000;

/// The slack over the source's equal-quality rate the ladder may climb to: 10 %, which compensates the losses of the
/// transcode (the codec's rate at equal quality is only an estimate, and the rung's segments run a little over it).
const CEILING_SLACK: f64 = 1.1;

/// The highest total rate (video at the client's max, audio on top) the ABR may pick for `o`'s stream, never above the
/// source's rate at H.264's equal quality (`CEILING_SLACK` over it); None when the stream is not adapted: no video, no
/// client max, a fMP4 stream, a forced copy, or a copy that cannot take a cap in place (`in_place`). `base` is `planned` for `o`.
pub(super) fn ceiling(item: &Item, o: &Output, base: &Plan) -> Option<i64> {
    let video = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"))?;
    if base.fmp4 || o.force_copy || (base.copy_video && !in_place(item, base)) {
        return None;
    }
    // The client's own max (`network::set_client_max`, restored after a restart). Without one, a URL with no rate is not
    // adapted, and a URL's rate, which may be a stall cap PlaybackInfo lowered, does not bound the ladder.
    let asked = match o.device_id.as_deref().and_then(network::client_max) {
        Some(total) => total,
        None => {
            if o.video_bit_rate.is_none() {
                return None;
            }
            DEFAULT_CLIENT_MAX
        }
    };
    // The source's rate at equal quality in the codec encoded (`scale_bitrate`, Jellyfin's ScaleBitrate factors): 5 Mbit/s
    // of HEVC is some 8 of H.264, and the ladder may climb that far.
    let codec = video.codec.as_deref();
    let out = if base.hevc { "hevc" } else { "h264" };
    let equal = video.bit_rate.map_or(i64::MAX, |b| ((b as f64 * codec_factor(Some(out)) / codec_factor(codec)).max(b as f64) * CEILING_SLACK) as i64);
    Some(asked.min(equal.saturating_add(base.audio_param)))
}

/// Jellyfin's ScaleBitrate codec factors: the bitrate of a codec at the quality of H.264's, as a share.
fn codec_factor(codec: Option<&str>) -> f64 {
    match codec {
        Some("hevc" | "h265" | "vp9") => 0.6,
        Some("av1") => 0.5,
        _ => 1.0,
    }
}

/// The width `planned` normalizes a video rate to, when it sizes the picture from the bitrate: the ABR keeps a resolution
/// until its bitrate is past the boundary. None when the client asked a size.
pub(super) fn width_at(o: &Output, rate: i64) -> Option<i64> {
    if o.width.is_some() || o.height.is_some() {
        return None;
    }
    // `rate` is the video rate (the ABR's closure takes the audio off first): the capped picture sizes it as `plan` does.
    if let Some((w, _)) = capped_size(rate, None, (o.max_width, o.max_height), o.max_framerate.or(o.framerate)) {
        return Some(w);
    }
    normalize(
        scale_bitrate(rate, Some("h264"), "h264"),
        o.max_width,
        o.max_height,
        o.max_framerate.or(o.framerate),
    )
    .0
}

/// Whether `plan`'s stream can take a cap on its next segment. A copied H.264 video in MPEG-TS turns into a `keyed` H.264
/// transcode, which the player decodes as the same stream. Not another copy: the player cannot change codec without a
/// discontinuity its playlist does not have (the picture freezes), and HEVC does not encode in real time in software
/// (0.6x at 480p on a 22-core Xeon). Nor an fMP4 stream, its header fixes codec and size. Those restart (`network::Verdict`).
fn in_place(item: &Item, plan: &Plan) -> bool {
    let codec = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video")).and_then(|v| v.codec.as_deref());
    !plan.fmp4 && (!plan.copy_video || (codec == Some("h264") && !plan.hevc))
}

/// The copy a `keyed` transcode took over, for an encoder that cannot put its key frames where asked (`Video::gop_only`).
fn uncapped(item: &Item, o: &Output, options: &hardware::Options) -> Plan {
    planned(item, o, options)
}

/// Jellyfin's `CanStreamCopyVideo` and `CanStreamCopyAudio`, then the encoder settings of `EncodingHelper`.
fn planned(item: &Item, o: &Output, options: &hardware::Options) -> Plan {
    planned_media(item.media_data(), o, options)
}

/// `planned` for the file's `media`, as the tests plan a file that has no `Item` to load.
fn planned_media(media: Option<&Media>, o: &Output, options: &hardware::Options) -> Plan {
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
    let video = find("Video", o.video_stream_index);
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
                    && o.max_video_bit_depth.is_none_or(|m| v.bit_depth.is_none_or(|d| d <= m))
                    && (o.require_avc != Some(true) || v.is_avc == Some(true))
                    && (o.require_non_anamorphic != Some(true) || v.is_anamorphic != Some(true))
                    && o.max_ref_frames.is_none_or(|m| v.ref_frames.is_none_or(|r| r <= m))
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
    let exact = (o.width.is_some() || o.height.is_some()) && video.is_some_and(|v| v.width.is_some() && v.height.is_some());
    let (width, height) = match video_bitrate {
        // Jellyfin's OutputWidth and OutputHeight: the size asked, clamped to the maximum; without a source size, the asked one.
        _ if o.width.is_some() || o.height.is_some() => match video.and_then(|v| Some((v.width?, v.height?))) {
            Some(size) => {
                let (w, h) = resize(size, (o.width, o.height), (o.max_width, o.max_height));
                (Some(w), Some(h))
            }
            None => (o.max_width.or(o.width), o.max_height.or(o.height)),
        },
        // shortcut: Jellyfin also normalizes a missing VideoBitRate as 0 bit/s, down to 416 pixels; larafin keeps the size.
        Some(rate) => normalize(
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
    let video_map = video.and_then(|v| v.index).map_or("0:v:0".to_owned(), |i| format!("0:{}", crate::models::file_index(streams, i)));
    let asked = o
        .max_audio_channels
        .or(o.audio_channels)
        .or(o.transcoding_max_audio_channels);
    // The master playlist writes `AudioCodec=copy` once it knows the track is copied. A track `reproducible` does not cover is
    // never copied, even when the client asks `copy` first: it is encoded from the first segment.
    let copy_audio = o.allow_audio_stream_copy != Some(false)
        && audio.is_some_and(|a| {
            reproducible(a)
                && (audios.first().is_some_and(|c| c == "copy")
                    || (audios.iter().any(|c| a.codec.as_deref() == Some(c))
                        && within(asked, a.channels)
                        && o.audio_bit_rate.is_none_or(|b| a.bit_rate.is_none_or(|s| s <= b))
                        && o.audio_sample_rate
                            .is_none_or(|r| a.sample_rate.is_some_and(|s| s > 0 && s <= r))))
        });
    // The encoded codec: for a track `reproducible` does not cover, the first of eac3, aac, ac3 the client lists, else the
    // list's first; otherwise the list's first, with `copy` read as aac.
    let listed: Vec<&str> = audios.iter().map(String::as_str).filter(|c| *c != "copy").collect();
    let codec = match audio {
        Some(a) if !reproducible(a) => ["eac3", "aac", "ac3"]
            .into_iter()
            .find(|c| listed.contains(c))
            .or(listed.first().copied())
            .unwrap_or("aac"),
        _ => match audios.first().map(String::as_str) {
            Some("copy") | None => "aac",
            Some(first) => first,
        },
    };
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
    let audio_bitrate = audio_bitrate(o.audio_bit_rate, input.unwrap_or(0), channels.unwrap_or(0));
    let audio_out = if copy_audio {
        audio.and_then(|a| a.codec.clone()).unwrap_or_default()
    } else {
        codec.to_owned()
    };
    let audio_param = if ["alac", "ape", "flac", "mlp", "truehd", "wavpack"].contains(&audio_out.as_str()) {
        audio.and_then(|a| a.bit_rate).unwrap_or(0)
    } else {
        audio_bitrate
    };
    let (audio_codec, channels, audio_bitrate, sample_rate) = if copy_audio {
        (None, None, None, None)
    } else {
        (Some(encoder), channels, Some(audio_bitrate), o.audio_sample_rate)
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
        keyed: copy_video,
        hevc,
        fmp4,
        m2ts: o.enable_mpegts_m2ts_mode == Some(true) && !fmp4,
        exact,
        segment_ms,
        width,
        height,
        video_bitrate,
        video: hardware::Video::software(hevc),
        burn,
        audio: audio.cloned(),
        audio_map,
        video_map,
        audio_codec,
        audio_profile: None,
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
    listed.split([',', '|']).map(str::trim).any(|r| {
        r.eq_ignore_ascii_case(range)
            || [fallback, static_layer]
                .into_iter()
                .flatten()
                .any(|f| r.eq_ignore_ascii_case(f))
    })
}

/// Jellyfin's profile order per codec (`GetVideoProfileScore`): a source profile ranked above the asked one is not copied.
const PROFILE_RANKS: [(&str, &[&str]); 3] = [
    (
        "h264",
        &[
            "constrainedbaseline",
            "baseline",
            "extended",
            "main",
            "high",
            "progressivehigh",
            "constrainedhigh",
            "high10",
        ],
    ),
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
        "h264" => (
            &o.h264_profile,
            &o.h264_level,
            &o.h264_video_bit_depth,
            &o.h264_deinterlace,
        ),
        "hevc" => (
            &o.hevc_profile,
            &o.hevc_level,
            &o.hevc_video_bit_depth,
            &o.hevc_deinterlace,
        ),
        "av1" => (&o.av1_profile, &o.av1_level, &o.av1_video_bit_depth, &None),
        _ => (&None, &None, &None, &None),
    };
    let squash = |p: &str| p.replace(' ', "").to_ascii_lowercase();
    let rank = |p: &str| {
        PROFILE_RANKS
            .iter()
            .find(|(c, _)| *c == codec)
            .and_then(|(_, ranks)| ranks.iter().position(|r| *r == squash(p)))
    };
    let asked: Vec<String> = profile
        .as_deref()
        .unwrap_or_default()
        .split([',', '|'])
        .map(squash)
        .filter(|p| !p.is_empty())
        .collect();
    let profile_ok = match (asked.first(), v.profile.as_deref().filter(|p| !p.is_empty())) {
        (Some(first), Some(source)) if !asked.contains(&squash(source)) => {
            rank(source).is_some_and(|s| rank(first).is_some_and(|f| s <= f))
        }
        _ => true,
    };
    let number = |text: &Option<String>| text.as_deref().and_then(|t| t.trim().parse::<f64>().ok());
    let level_ok = number(level).is_none_or(|max| v.level.is_none_or(|l| l <= max));
    let depth_ok = number(depth).is_none_or(|max| v.bit_depth.is_none_or(|d| d as f64 <= max));
    let deinterlaced =
        o.de_interlace == Some(true) || deinterlace.as_deref().is_some_and(|d| d.eq_ignore_ascii_case("true"));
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
            2_000_001..=3_000_000 => rate * 2,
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
            4_000_001..=8_000_000 => 1.2,
            8_000_001..=12_000_000 => 1.1,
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
    let scale = (codec_factor(Some(output)) / codec_factor(input)).max(1.0);
    let scale = match bitrate {
        ..=500_000 => scale.max(4.0),
        500_001..=1_000_000 => scale.max(3.0),
        1_000_001..=2_000_000 => scale.max(2.5),
        2_000_001..=3_000_000 => scale.max(2.0),
        30_000_000.. => 1.0,
        _ => scale,
    };
    (bitrate as f64 * scale).round_ties_even() as i64
}

/// The picture a capped video rate sizes to, at the source's aspect (16:9 when unknown): 426, 640, 854 or 1280 wide, clamped to
/// the maximum. 1280 holds up to 3 Mbit/s: the planner boosts a rate up to there (`scale_bitrate`), so it could size a picture
/// bigger than this one. Past 3 Mbit/s it is 1280 while the un-boosted `normalize` at `fps` gives 1280 or less, else None, where
/// the planner's `normalize` sizes it. The picture never shrinks as the rate rises, at any frame rate.
fn capped_size(video: i64, source: Option<(i64, i64)>, max: (Option<i64>, Option<i64>), fps: Option<f64>) -> Option<(i64, i64)> {
    let width = match video {
        ..450_000 => 426,
        ..800_000 => 640,
        ..HD_VIDEO_RATE => 854,
        ..=3_000_000 => 1280,
        _ => match normalize(video, None, None, fps).0 {
            Some(width) if width <= 1280 => 1280,
            _ => return None,
        },
    };
    Some(resize(source.unwrap_or((1920, 1080)), (Some(width), None), max))
}

/// `ResolutionNormalizer.Normalize`: the widest size the h264 rate serves well at 30 fps. The source's size is no bound: the
/// encoder's scale takes the smaller of the source and the size, so a picture is never scaled up.
fn normalize(
    h264: i64,
    max_width: Option<i64>,
    max_height: Option<i64>,
    fps: Option<f64>,
) -> (Option<i64>, Option<i64>) {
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
        // Past Jellyfin's table: 1440p from 10 and 4K from 17.5 Mbit/s at 30 fps (8 and 14 at 24), Apple's HEVC rungs for
        // those sizes in H.264, a picture slightly compressed rather than one a step smaller.
        (1920, 10_000_000),
        (2560, 17_500_000),
        (3840, 50_000_000),
    ];
    let Some(&(width, _)) = SIZES.iter().find(|(_, max)| reference <= *max) else {
        return (max_width, max_height);
    };
    let width = width.min(max_width.unwrap_or(width));
    (Some(width), max_height.filter(|_| max_width == Some(width)))
}

/// `DrawingUtils.Resize`: the asked size, or the aspect kept from the one side asked, then clamped to the maximum.
fn resize(size: (i64, i64), asked: (Option<i64>, Option<i64>), max: (Option<i64>, Option<i64>)) -> (i64, i64) {
    let (source_w, source_h) = (size.0 as f64, size.1 as f64);
    let (mut w, mut h) = size;
    match asked {
        (Some(aw), Some(ah)) if aw > 0 && ah > 0 => (w, h) = (aw, ah),
        (_, Some(ah)) if ah > 0 => (w, h) = ((ah as f64 / source_h * source_w).round_ties_even() as i64, ah),
        (Some(aw), _) if aw > 0 => (w, h) = (aw, (aw as f64 / source_w * source_h).round_ties_even() as i64),
        _ => {}
    }
    if let Some(mh) = max.1.filter(|m| *m > 0 && *m < h) {
        (w, h) = ((mh as f64 / h as f64 * w as f64).round_ties_even() as i64, mh);
    }
    if let Some(mw) = max.0.filter(|m| *m > 0 && *m < w) {
        (w, h) = (mw, (mw as f64 / w as f64 * h as f64).round_ties_even() as i64);
    }
    (w, h)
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
            lead: 0.0,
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
                lead: if n == 0 { keys.first().map_or(0.0, |k| k.0) } else { 0.0 },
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
    if !plan.keyed {
        // The exact runtime in ticks: 30.021 s ends on a 3.021 s segment, 30.6 s on a 0.6 s one.
        return Ok(equal_cuts(
            runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).or_abort(404)?,
            plan.segment_ms as f64 / 1000.0,
        ));
    }
    let file = item.local_path()?;
    if let Some(keys) = index(&file).await? {
        let key = format!("hls:span:{}:{}", file.display(), stamp(&file).await);
        let (start, duration, first) = cache::store("memory")?
            .remember(&key, 1.days(), || cues::span(ffprobe, &file))
            .await?;
        let keys: Vec<(f64, usize)> = keys.into_iter().map(|t| (t - start, 0)).collect();
        let mut cuts = split(&keys, 0, duration, plan.segment_ms as f64 / 1000.0);
        // The index rounds the first key frame to 0; the packet itself decides where ffmpeg starts counting.
        cuts[0].lead = first - start;
        return Ok(cuts);
    }
    let key = keyframes(ffprobe, item).await?;
    Ok(keyframe_cuts(
        &String::from_utf8_lossy(
            &storage::disk("local")?
                .get_with_limit(&key, CACHED_SEGMENT_LIMIT)
                .await?,
        ),
        plan.segment_ms as f64 / 1000.0,
    ))
}

/// The key frames of `file`'s Matroska index, kept in memory with the file's size and date.
async fn index(file: &Path) -> laravel::Result<Option<Vec<f64>>> {
    let key = format!("hls:keys:{}:{}", file.display(), stamp(file).await);
    let file = file.to_owned();
    let read = || async move { Ok(laravel::task::spawn_blocking(move || cues::keyframes(&file)).await?) };
    cache::store("memory")?.remember(&key, 1.days(), read).await
}

/// Whether `file`'s key frames come from its Matroska index: nothing to probe ahead.
pub(crate) async fn indexed(file: &Path) -> bool {
    index(file).await.is_ok_and(|keys| keys.is_some())
}

/// Reads the key frames of `item`'s file with ffprobe once per file size and date; returns their cache key.
pub(crate) async fn keyframes(ffprobe: &str, item: &Item) -> laravel::Result<String> {
    let file = item.local_path()?;
    let key = format!("hls-cache/{}/keyframes-{}.csv", item.id.simple(), stamp(&file).await);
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
    let cached = key.clone();
    laravel::task::spawn(async move {
        let _probing = turn::turn(&MAKING, cached.clone()).await;
        let cache = storage::disk("local")?;
        if !cache.exists(&cached).await? {
            let probe = Process::new(args).timeout(10.minutes()).run().await?;
            cache
                .put(&cached, probe.ensure_successful()?.output_bytes().to_vec())
                .await?;
        }
        Ok::<(), laravel::Error>(())
    })
    .await??;
    Ok(key)
}

/// The keys of the files being made: one asking for a file under way waits for it instead of running ffmpeg again.
static MAKING: LazyLock<turn::Turns> = LazyLock::new(Default::default);

async fn stamp(file: &Path) -> String {
    let meta = tokio::fs::metadata(file).await.ok();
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

/// The VOD playlist of `item` for `output`, as Jellyfin writes it; `url(n, extension, ticks)` names segment `n`, -1 the
/// fMP4 header, with `ticks` the `runtimeTicks` and `actualSegmentLengthTicks` query Jellyfin's main playlist adds.
pub async fn playlist(
    ffprobe: &str,
    item: &Item,
    output: &Output,
    url: impl Fn(i64, &str, &str) -> String,
) -> laravel::Result<String> {
    let plan = plan(item, output, &hardware::options().await?);
    let cuts = cuts(ffprobe, item, &plan).await?;
    let (ext, version) = if plan.fmp4 { ("mp4", 7) } else { ("ts", 3) };
    let target = cuts.iter().map(|c| c.end - c.start).fold(0.0, f64::max).ceil();
    let mut out = format!(
        "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-VERSION:{version}\n#EXT-X-TARGETDURATION:{target}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    // Every encoded segment starts on a key frame. Without the tag, ExoPlayer downloads the last segment again each time it
    // changes variant: a quarter of the bytes on a weak link.
    if !plan.copy_video {
        out += "#EXT-X-INDEPENDENT-SEGMENTS\n";
    }
    if plan.fmp4 {
        out += &format!("#EXT-X-MAP:URI=\"{}\"\n", url(-1, ext, "&runtimeTicks=0&actualSegmentLengthTicks=0"));
    }
    let mut runtime = 0i64;
    for (n, cut) in cuts.iter().enumerate() {
        let ticks = ((cut.end - cut.start) * 1e7) as i64;
        let query = format!("&runtimeTicks={runtime}&actualSegmentLengthTicks={ticks}");
        out += &format!("#EXTINF:{:.6}, nodesc\n{}\n", cut.end - cut.start, url(n as i64, ext, &query));
        runtime += ticks;
    }
    Ok(out + "#EXT-X-ENDLIST\n")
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
        let asked = |r: Option<&str>| super::Output {
            hevc_range_type: r.map(String::from),
            ..Default::default()
        };
        assert!(super::shows_range(&asked(Some("SDR,HDR10,HLG")), &v));
        assert!(!super::shows_range(&asked(Some("SDR")), &v));
        assert!(super::shows_range(&asked(None), &v));
        let plus = super::MediaStream {
            hdr10_plus_present_flag: Some(true),
            ..v
        };
        assert!(
            super::shows_range(&asked(Some("SDR,HDR10")), &plus),
            "HDR10+ plays as HDR10"
        );
    }

    #[test]
    fn a_source_beyond_the_asked_codec_limits_is_encoded() {
        let high10 = super::MediaStream {
            codec: Some("h264".into()),
            profile: Some("High 10".into()),
            level: Some(51.0),
            bit_depth: Some(10),
            ..Default::default()
        };
        let asked = |profile: &str, level: &str| super::Output {
            h264_profile: Some(profile.into()),
            h264_level: Some(level.into()),
            ..Default::default()
        };
        assert!(!super::within_codec_limits(&asked("high,main,baseline", "52"), &high10));
        assert!(super::within_codec_limits(&asked("high,main,high10", "52"), &high10));
        assert!(!super::within_codec_limits(&asked("high 10", "42"), &high10));
        assert!(super::within_codec_limits(&super::Output::default(), &high10));
        let interlaced = super::MediaStream {
            is_interlaced: Some(true),
            ..high10
        };
        let deinterlace = super::Output {
            h264_deinterlace: Some("true".into()),
            ..Default::default()
        };
        assert!(!super::within_codec_limits(&deinterlace, &interlaced));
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
    fn the_uncapped_planner_is_pinned() {
        use super::{audio_bitrate, normalize, scale_bitrate};
        // Uncapped helpers, pinned so a change to them is deliberate.
        assert_eq!(audio_bitrate(None, 2, 2), 256_000);
        assert_eq!(audio_bitrate(None, 6, 6), 640_000);
        assert_eq!(audio_bitrate(Some(128_000), 2, 2), 128_000);
        assert_eq!(scale_bitrate(300_000, Some("h264"), "h264"), 1_200_000);
        assert_eq!(scale_bitrate(700_000, Some("h264"), "h264"), 2_100_000);
        assert_eq!(normalize(2_000_000, None, None, None), (Some(960), None));
        assert_eq!(normalize(8_000_000, None, None, None), (Some(1920), None));
    }

    /// For each total rate the video rate, the width `plan` sizes and whether the audio is compressed, with the audio planned
    /// at 128 kbit/s: the video takes the rest, at least half the total. The format is unknown here (no `audio_out`), so
    /// `low_audio` cannot lower it and nothing is compressed under 720p; the video is the same as a compressed one's would be,
    /// since 128 kbit/s stays the planned audio. The compression itself is pinned by the `a_cap_under_720p_*` tests. Above
    /// 2.8 Mbit/s the picture comes from `normalize`.
    #[test]
    fn the_capped_table_sizes_each_total_as_the_planner_does() {
        use super::{capped_share, capped_size, normalize};
        let plan = planned_with_audio(128_000);
        // (total, video, width, compressed)
        let expected: [(i64, i64, i64, bool); 8] = [
            (200_000, 100_000, 426, false),
            (300_000, 172_000, 426, false),
            (500_000, 372_000, 426, false),
            (700_000, 572_000, 640, false),
            (1_000_000, 872_000, 854, false),
            (2_000_000, 1_872_000, 1280, false),
            (4_000_000, 3_872_000, 1280, false),
            (8_000_000, 7_872_000, 1920, false),
        ];
        for (total, video, width, low) in expected {
            let (got_video, got_low) = capped_share(&plan, total);
            let got_width = match capped_size(got_video, None, (None, None), None) {
                Some((w, _)) => w,
                None => normalize(got_video, None, None, None).0.unwrap(),
            };
            assert_eq!(got_video, video, "video at {total}");
            assert_eq!(got_width, width, "width at {total}");
            assert_eq!(got_low, low, "compressed at {total}");
        }
    }

    #[test]
    fn the_size_follows_the_bitrate_like_resolution_normalizer() {
        use super::{normalize, scale_bitrate};
        assert_eq!(normalize(3_000_000, Some(1920), Some(1080), Some(23.976)), (Some(1280), None));
        // A rate past a 2 Mbit/s source is sized by the table, not by the source: 3 Mbit/s is 960 wide, not 1080p.
        assert_eq!(normalize(3_000_000, Some(1920), Some(1080), None), (Some(960), None));
        assert_eq!(normalize(1_000_000, None, Some(720), None), (Some(768), None));
        assert_eq!(normalize(6_000_000, Some(1280), Some(720), Some(60.0)), (Some(1280), Some(720)));
        assert_eq!(normalize(60_000_000, None, None, None), (None, None));
        assert_eq!(scale_bitrate(4_000_000, Some("hevc"), "h264"), 6_666_667);
        assert_eq!(scale_bitrate(400_000, Some("h264"), "hevc"), 1_600_000);
    }

    /// The picture never shrinks as the rate rises, at any frame rate, over every rung the ABR can take. Past the table's top
    /// the width is the source's own, so no table width reads as the widest.
    #[test]
    fn the_picture_never_shrinks_as_the_rate_rises() {
        for fps in [23.976, 25.0, 30.0, 50.0, 60.0] {
            let o = super::Output { framerate: Some(fps), ..Default::default() };
            let mut last = 0;
            for rung in (0..=larafin_abr::index_under(50_000_000)).map(larafin_abr::rate) {
                let width = super::width_at(&o, rung).unwrap_or(i64::MAX);
                assert!(width >= last, "fps {fps}: width {width} at {rung} after {last}");
                last = width;
            }
        }
    }

    /// Under a cap under 600 kbit/s surround keeps its format at 192 kbit/s, from 600 kbit/s at 256; AAC 7.1 stays at 320.
    #[test]
    fn surround_drops_to_192_under_600_kbit_s() {
        let ac3 = super::Plan { audio_out: "ac3".to_owned(), audio: Some(source("ac3", 6, 48_000)), ..planned_with_audio(640_000) };
        assert_eq!(super::low_audio(&ac3, 599_999).map(|l| l.bitrate), Some(192_000));
        assert_eq!(super::low_audio(&ac3, 600_000).map(|l| l.bitrate), Some(256_000));
        let aac71 = super::Plan { audio_out: "aac".to_owned(), audio: Some(source("aac", 8, 48_000)), ..planned_with_audio(640_000) };
        assert_eq!(super::low_audio(&aac71, 300_000).map(|l| l.bitrate), Some(320_000));
    }

    /// Audio and picture fit every rung from the floor up, for a 5.1 AC-3 copy at 640 kbit/s and an AAC stereo at 384 kbit/s:
    /// the picture takes what the compressed audio leaves, and the audio's codec and channels never change.
    #[test]
    fn audio_and_picture_fit_every_rung_from_the_floor() {
        let rungs: Vec<i64> = (0..=larafin_abr::index_under(5_000_000)).map(larafin_abr::rate).collect();
        let ac3 = super::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(crate::models::MediaStream { bit_rate: Some(640_000), ..source("ac3", 6, 48_000) }),
            ..planned_with_audio(640_000)
        };
        let aac = super::Plan { audio_out: "aac".to_owned(), audio: Some(source("aac", 2, 48_000)), ..planned_with_audio(384_000) };
        let cases = [
            (ac3, super::Output { audio_bit_rate: Some(640_000), ..Default::default() }, "ac3", 6),
            (aac, super::Output { audio_bit_rate: Some(384_000), ..Default::default() }, "aac", 2),
        ];
        for (plan, asked, codec, channels) in cases {
            for &rung in &rungs {
                let lowered = super::lowered_output(&asked, &plan, rung, true);
                let audio = lowered.audio_bit_rate.expect("the audio has a rate");
                let video = lowered.video_bit_rate.expect("the video has a rate");
                assert!(audio + video <= rung, "{codec} at {rung}: audio {audio} and video {video}");
                assert_eq!(lowered.audio_codec.as_deref().unwrap_or(codec), codec, "codec at {rung}");
                assert_eq!(lowered.audio_channels.unwrap_or(channels), channels, "channels at {rung}");
            }
        }
    }

    /// A rate at or above a source's is sized by the table too, not by the source: at 23.976 fps the rate times 30/fps is
    /// compared with each size's ceiling, so 8 Mbit/s is 1080p, 12 is 1440p and 25 is 4K.
    #[test]
    fn a_rate_past_the_source_is_sized_by_the_table() {
        use super::normalize;
        assert_eq!(normalize(7_000_000, Some(4096), Some(4096), Some(23.976)), (Some(1920), None));
        assert_eq!(normalize(12_000_000, Some(4096), Some(4096), Some(23.976)), (Some(2560), None));
        assert_eq!(normalize(25_000_000, Some(4096), Some(4096), Some(23.976)), (Some(3840), None));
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

    /// A software transcode's plan, its audio planned at `audio_param` bit/s.
    fn planned_with_audio(audio_param: i64) -> super::Plan {
        super::Plan {
            copy_video: false,
            keyed: false,
            hevc: false,
            fmp4: false,
            m2ts: false,
            segment_ms: 0,
            exact: false,
            width: None,
            height: None,
            video_bitrate: None,
            video: super::hardware::Video::software(false),
            burn: None,
            audio: None,
            audio_map: String::new(),
            video_map: String::new(),
            audio_codec: None,
            audio_profile: None,
            channels: None,
            audio_bitrate: None,
            sample_rate: None,
            audio_out: String::new(),
            audio_param,
            fps: None,
        }
    }

    /// A cap giving 720p or more keeps the audio asked; only the video takes the cap. Under 720p it is compressed instead
    /// (`a_cap_under_720p_compresses_the_audio`).
    #[test]
    fn a_cap_keeps_the_asked_audio_bitrate() {
        let plan = planned_with_audio(384_000);
        let asked = super::Output { audio_bit_rate: Some(384_000), ..Default::default() };
        for (cap, video) in [(2_000_000, 1_616_000), (3_000_000, 2_616_000)] {
            let lowered = super::lowered_output(&asked, &plan, cap, true);
            assert_eq!(lowered.audio_bit_rate, Some(384_000), "audio under a cap of {cap}");
            assert_eq!(lowered.audio_codec, None, "codec under a cap of {cap}");
            assert_eq!(lowered.video_bit_rate, Some(video), "video under a cap of {cap}");
        }
    }

    /// A source track of `codec`, `channels` wide at `sample_rate`.
    fn source(codec: &str, channels: i64, sample_rate: i64) -> crate::models::MediaStream {
        crate::models::MediaStream {
            kind: "Audio".to_owned(),
            codec: Some(codec.to_owned()),
            channels: Some(channels),
            sample_rate: Some(sample_rate),
            ..Default::default()
        }
    }

    /// Under 720p an AC-3 5.1 copy stays AC-3 5.1 at 256 kbit/s, never copied: the video takes the rest of the cap.
    #[test]
    fn a_cap_under_720p_compresses_ac3_surround_in_place() {
        let plan = super::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(source("ac3", 6, 48_000)),
            ..planned_with_audio(640_000)
        };
        let asked = super::Output { audio_bit_rate: Some(640_000), ..Default::default() };
        for (cap, video) in [(600_000, 344_000), (1_000_000, 744_000)] {
            let lowered = super::lowered_output(&asked, &plan, cap, true);
            assert_eq!(lowered.audio_codec.as_deref(), Some("ac3"), "codec under a cap of {cap}");
            assert_eq!(lowered.max_audio_channels, Some(6), "channels under a cap of {cap}");
            assert_eq!(lowered.audio_channels, Some(6), "channels under a cap of {cap}");
            assert_eq!(lowered.audio_sample_rate, Some(48_000), "sample rate under a cap of {cap}");
            assert_eq!(lowered.audio_bit_rate, Some(256_000), "audio under a cap of {cap}");
            assert_eq!(lowered.allow_audio_stream_copy, Some(false), "copy under a cap of {cap}");
            assert_eq!(lowered.video_bit_rate, Some(video), "video under a cap of {cap}");
        }
    }

    /// Under 720p an encoded AAC stereo stays AAC stereo, at 128 kbit/s; the video takes the rest of the cap.
    #[test]
    fn a_cap_under_720p_compresses_encoded_aac_stereo() {
        let plan = super::Plan {
            audio_out: "aac".to_owned(),
            audio_codec: Some("aac"),
            channels: Some(2),
            ..planned_with_audio(384_000)
        };
        let asked = super::Output { audio_bit_rate: Some(384_000), ..Default::default() };
        for (cap, video) in [(600_000, 472_000), (1_000_000, 872_000)] {
            let lowered = super::lowered_output(&asked, &plan, cap, true);
            assert_eq!(lowered.audio_codec.as_deref(), Some("aac"), "codec under a cap of {cap}");
            assert_eq!(lowered.max_audio_channels, Some(2), "channels under a cap of {cap}");
            assert_eq!(lowered.audio_bit_rate, Some(128_000), "audio under a cap of {cap}");
            assert_eq!(lowered.allow_audio_stream_copy, Some(false), "copy under a cap of {cap}");
            assert_eq!(lowered.video_bit_rate, Some(video), "video under a cap of {cap}");
        }
    }

    /// A TrueHD copy cannot be compressed: under 720p the audio stays as asked and the video takes the planned rate's rest.
    #[test]
    fn a_truehd_copy_is_not_compressed_under_720p() {
        let plan = super::Plan {
            audio_out: "truehd".to_owned(),
            audio: Some(source("truehd", 6, 48_000)),
            ..planned_with_audio(1_500_000)
        };
        let asked = super::Output { audio_bit_rate: Some(1_500_000), ..Default::default() };
        let cap = 1_000_000;
        let lowered = super::lowered_output(&asked, &plan, cap, true);
        assert_eq!(lowered.audio_codec, None);
        assert_eq!(lowered.audio_bit_rate, Some(1_500_000));
        assert_eq!(lowered.allow_audio_stream_copy, None);
        assert_eq!(lowered.video_bit_rate, Some(super::capped_video_rate(&plan, cap)));
    }

    /// An E-AC-3 7.1 copy holds more channels than E-AC-3 does at a lower rate: the audio stays as asked.
    #[test]
    fn an_eac3_7_1_copy_is_not_compressed_under_720p() {
        let plan = super::Plan {
            audio_out: "eac3".to_owned(),
            audio: Some(source("eac3", 8, 48_000)),
            ..planned_with_audio(640_000)
        };
        let asked = super::Output { audio_bit_rate: Some(640_000), ..Default::default() };
        let lowered = super::lowered_output(&asked, &plan, 600_000, true);
        assert_eq!(lowered.audio_codec, None);
        assert_eq!(lowered.audio_bit_rate, Some(640_000));
        assert_eq!(lowered.max_audio_channels, None);
        assert_eq!(lowered.video_bit_rate, Some(super::capped_video_rate(&plan, 600_000)));
    }

    /// An AC-3 stereo copy at 192 kbit/s is not lowered: 192 kbit/s is not below its planned rate.
    #[test]
    fn an_ac3_stereo_copy_at_its_low_rate_is_not_compressed() {
        let plan = super::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(source("ac3", 2, 48_000)),
            ..planned_with_audio(192_000)
        };
        let asked = super::Output { audio_bit_rate: Some(192_000), ..Default::default() };
        let lowered = super::lowered_output(&asked, &plan, 600_000, true);
        assert_eq!(lowered.audio_codec, None);
        assert_eq!(lowered.audio_bit_rate, Some(192_000));
        assert_eq!(lowered.video_bit_rate, Some(super::capped_video_rate(&plan, 600_000)));
    }

    /// A copied track is compared at its source's rate: an E-AC-3 5.1 already at 192 kbit/s stays copied, at 640 it is lowered.
    #[test]
    fn a_copy_is_not_encoded_above_its_source_rate() {
        for (rate, low) in [(192_000, None), (640_000, Some(256_000))] {
            let track = crate::models::MediaStream { bit_rate: Some(rate), ..source("eac3", 6, 48_000) };
            let plan = super::Plan { audio_out: "eac3".to_owned(), audio: Some(track), ..planned_with_audio(640_000) };
            assert_eq!(super::low_audio(&plan, 5_000_000).map(|l| l.bitrate), low, "source at {rate}");
        }
    }

    /// Atmos and the layouts encoded in another one are not reproduced: they are encoded from the first segment.
    #[test]
    fn atmos_and_odd_layouts_are_not_reproducible() {
        let atmos = crate::models::MediaStream { profile: Some("Dolby Digital Plus + Dolby Atmos".to_owned()), ..source("eac3", 6, 48_000) };
        assert!(!super::reproducible(&atmos));
        assert!(!super::reproducible(&source("ac3", 5, 48_000)));
        assert!(super::reproducible(&source("eac3", 6, 48_000)));
    }

    /// An HE-AAC copy under 720p keeps its HE-AAC profile at a lower bitrate: `libfdk_aac` encodes it, never AAC-LC.
    #[test]
    fn an_he_aac_copy_is_lowered_in_its_profile() {
        let mut stream = source("aac", 2, 48_000);
        stream.profile = Some("HE-AAC".to_owned());
        // Planned at 256 kbit/s, as `planned` plans a 2-channel copy with 384 kbit/s asked.
        let plan = super::Plan {
            audio_out: "aac".to_owned(),
            audio: Some(stream.clone()),
            ..planned_with_audio(256_000)
        };
        let low = super::low_audio(&plan, 600_000).expect("HE-AAC is reproducible");
        assert_eq!((low.codec, low.profile, low.bitrate), ("aac", Some("aac_he"), 128_000));
        // Planned at 128 kbit/s already, 128 kbit/s is not lower: nothing changes.
        assert_eq!(super::low_audio(&super::Plan { audio_param: 128_000, ..plan.clone() }, 600_000), None);
        stream.profile = Some("HE-AACv2".to_owned());
        let v2 = super::Plan { audio: Some(stream), audio_param: 256_000, ..plan };
        assert_eq!(super::low_audio(&v2, 600_000).and_then(|l| l.profile), Some("aac_he_v2"));
    }

    /// An HE-AAC track lowered under 720p is encoded by `libfdk_aac` in its HE profile, with the 128 kbit/s asked.
    #[test]
    fn an_he_aac_track_is_encoded_as_he_under_720p() {
        let mut stream = source("aac", 2, 48_000);
        stream.profile = Some("HE-AAC".to_owned());
        let media = crate::models::Media {
            container: Some("mkv".to_owned()),
            streams: vec![stream],
            ..Default::default()
        };
        let options = super::hardware::Options::default();
        let asked = super::Output { audio_codec: Some("aac".to_owned()), audio_bit_rate: Some(384_000), ..Default::default() };
        let full = super::planned_media(Some(&media), &asked, &options);
        assert_eq!((full.audio_codec, full.audio_profile), (None, None), "copied at full rate");
        let low = super::low_audio(&full, 600_000).expect("lowered");
        let mut lower = super::planned_media(Some(&media), &super::lowered_output(&asked, &full, 600_000, true), &options);
        super::lowered_encoder(&mut lower, low);
        assert_eq!(lower.audio_codec, Some("libfdk_aac"));
        assert_eq!(lower.audio_profile, Some("aac_he"));
        assert_eq!(lower.audio_bitrate, Some(128_000));
        assert_eq!(lower.channels, Some(2));
    }

    fn media_of(streams: Vec<crate::models::MediaStream>) -> crate::models::Media {
        crate::models::Media { container: Some("mkv".to_owned()), streams, ..Default::default() }
    }

    /// Full-rate audio of a TrueHD 7.1 source, planned for `codecs` as the client asks it.
    fn truehd_plan(codecs: &str, copy: Option<bool>) -> super::Plan {
        let media = media_of(vec![source("truehd", 8, 48_000)]);
        let asked = super::Output {
            audio_codec: Some(codecs.to_owned()),
            allow_audio_stream_copy: copy,
            ..Default::default()
        };
        super::planned_media(Some(&media), &asked, &super::hardware::Options::default())
    }

    /// A TrueHD source is never copied when transcoded: encoded from the first segment in E-AC-3 when the client lists it.
    #[test]
    fn a_truehd_source_is_encoded_not_copied() {
        for codecs in ["aac,ac3,eac3", "copy,aac,ac3,eac3"] {
            let plan = truehd_plan(codecs, None);
            assert_eq!(plan.audio_codec, Some("eac3"), "encoder for {codecs}");
            assert_eq!(plan.channels, Some(6), "channels for {codecs}");
            assert_eq!(plan.audio_out, "eac3", "format for {codecs}");
            assert_eq!(plan.audio_bitrate, Some(640_000), "full-rate bitrate for {codecs}");
        }
        assert_eq!(truehd_plan("aac", None).audio_codec, Some("aac"), "only aac listed");
        assert_eq!(truehd_plan("copy", None).audio_codec, Some("aac"), "copy alone has no codec to encode");
    }

    /// The copy rule: an AC-3 5.1 source is still copied with `copy` first, and a TrueHD one under `allow_audio_stream_copy=false`
    /// is encoded in the same way.
    #[test]
    fn a_reproducible_source_is_still_copied() {
        let media = media_of(vec![source("ac3", 6, 48_000)]);
        let asked = super::Output { audio_codec: Some("aac,ac3,eac3".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_out.as_str()), (None, "ac3"));
        let copy_first = super::Output { audio_codec: Some("copy,aac".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &copy_first, &super::hardware::Options::default());
        assert_eq!(plan.audio_codec, None, "copy first");
        let truehd = truehd_plan("aac,ac3,eac3", Some(false));
        assert_eq!(truehd.audio_codec, Some("eac3"));
    }

    /// The full-rate E-AC-3 5.1 bitrate is the planner's 640 kbit/s when nothing asks less.
    #[test]
    fn an_eac3_5_1_plan_is_planned_at_640_kbit_s() {
        let media = media_of(vec![source("eac3", 6, 48_000)]);
        let asked = super::Output { audio_codec: Some("eac3".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_bitrate, plan.audio_param), (None, None, 640_000), "copied: rate kept as param");
        let encoded = super::Output { allow_audio_stream_copy: Some(false), ..asked };
        let plan = super::planned_media(Some(&media), &encoded, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_bitrate), (Some("eac3"), Some(640_000)));
    }

    /// Under 720p an E-AC-3 5.1 encoded from TrueHD stays E-AC-3 5.1, at 256 kbit/s.
    #[test]
    fn a_truehd_source_lowered_under_720p_is_eac3_5_1() {
        let media = media_of(vec![source("truehd", 6, 48_000)]);
        let asked = super::Output { audio_codec: Some("eac3".to_owned()), audio_bit_rate: Some(640_000), ..Default::default() };
        let full = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        let low = super::low_audio(&full, 600_000).expect("E-AC-3 is reproducible");
        assert_eq!((low.codec, low.channels, low.bitrate), ("eac3", Some(6), 256_000));
        let lower = super::planned_media(Some(&media), &super::lowered_output(&asked, &full, 600_000, true), &super::hardware::Options::default());
        assert_eq!((lower.audio_codec, lower.channels, lower.audio_bitrate), (Some("eac3"), Some(6), Some(256_000)));
        assert_eq!(lower.audio_out, "eac3");
    }

    /// A lowered AC-3 5.1 stays AC-3 at 256 kbit/s in `planned`, with the same 6 channels and never copied.
    #[test]
    fn a_lowered_ac3_5_1_plans_as_ac3_at_256_kbit_s() {
        let media = media_of(vec![source("ac3", 6, 48_000)]);
        let asked = super::Output {
            audio_codec: Some("aac,ac3,eac3".to_owned()),
            audio_bit_rate: Some(640_000),
            ..Default::default()
        };
        let full = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        assert_eq!(full.audio_codec, None, "copied at full rate");
        let lower = super::planned_media(Some(&media), &super::lowered_output(&asked, &full, 600_000, true), &super::hardware::Options::default());
        assert_eq!((lower.audio_codec, lower.channels, lower.audio_bitrate), (Some("ac3"), Some(6), Some(256_000)));
    }

    /// The 720p boundary is the video tier of `capped_size`: with 384 kbit/s of audio, a video of 1.4 Mbit/s keeps it, 1 bit/s
    /// less compresses it, and the compressed video then takes the cap less the lowered 128 kbit/s.
    #[test]
    fn the_720p_boundary_is_the_video_tier() {
        let plan = super::Plan {
            audio_out: "aac".to_owned(),
            audio_codec: Some("aac"),
            channels: Some(2),
            ..planned_with_audio(384_000)
        };
        let asked = super::Output { audio_bit_rate: Some(384_000), ..Default::default() };
        let at = super::lowered_output(&asked, &plan, super::HD_VIDEO_RATE + 384_000, true);
        assert_eq!(at.audio_bit_rate, Some(384_000));
        assert_eq!(at.audio_codec, None);
        assert_eq!(at.video_bit_rate, Some(super::HD_VIDEO_RATE));
        let under = super::lowered_output(&asked, &plan, super::HD_VIDEO_RATE + 384_000 - 1, true);
        assert_eq!(under.audio_codec.as_deref(), Some("aac"));
        assert_eq!(under.audio_bit_rate, Some(128_000));
        assert_eq!(under.video_bit_rate, Some(super::HD_VIDEO_RATE + 384_000 - 1 - 128_000));
    }
}
