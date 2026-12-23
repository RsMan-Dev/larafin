//! Translates a rate into what the stream plays at: the picture's size (`capped_size`, `normalize`, `resize`, `width_at`), the
//! rungs the master playlist announces (`ladder`), and the audio a picture under 720p keeps (`low_audio`, `capped_share`,
//! `lowered_output`). Pure: no device state, no cache. The rate comes from the ABR (`larafin_abr`) or the planner.

use crate::models::{Item, MediaStream};

use super::hardware;
use super::{Output, Plan, ceiling, planned, scale_bitrate};

/// The video rate `capped_size` sizes to 1280 wide: below it the picture is under 720p.
pub(super) const HD_VIDEO_RATE: i64 = 1_400_000;

/// Under 720p, stereo AAC, MP3 and Opus keep their format at 128 kbit/s.
pub(super) const LOW_RATE_STEREO: i64 = 128_000;

/// Under 720p, stereo AC-3 and E-AC-3 keep their format at 192 kbit/s.
pub(super) const LOW_RATE_AC3_STEREO: i64 = 192_000;

/// Under 720p, 3 to 6 channels keep their format at 256 kbit/s.
pub(super) const LOW_RATE_SURROUND: i64 = 256_000;

/// Under 720p with a cap under `TIGHT_CAP`, 3 channels and more keep their format at 192 kbit/s: the picture needs the room.
pub(super) const LOW_RATE_SURROUND_TIGHT: i64 = 192_000;

/// The cap under which the surround audio drops to `LOW_RATE_SURROUND_TIGHT`.
pub(super) const TIGHT_CAP: i64 = 600_000;

/// The least picture a compressed audio leaves under a cap: 100 kbit/s.
pub(super) const MIN_VIDEO: i64 = 100_000;

/// Under 720p, 7 or 8 channels of AAC keep their format at 320 kbit/s.
pub(super) const LOW_RATE_AAC_7_1: i64 = 320_000;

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
pub(super) fn rung_size(o: &Output, source: (i64, i64), planned: &Plan) -> (i64, i64) {
    let capped = match planned.video_bitrate {
        Some(video) if o.width.is_none() && o.height.is_none() => capped_size(video, Some(source), (o.max_width, o.max_height), o.max_framerate.or(o.framerate)),
        _ => None,
    };
    capped.unwrap_or_else(|| resize(source, (None, None), (planned.width, planned.height)))
}

/// The video rate a total `cap` leaves the video: the audio keeps its full rate (`full_audio_rate`), the video takes the rest,
/// but at least half.
pub(super) fn capped_video_rate(plan: &Plan, cap: i64) -> i64 {
    video_share(full_audio_rate(plan), cap)
}

/// The rate the audio plays at in full: a copied track's source rate when it is known (a 5.1 copy may be 192 kbit/s, not
/// the 640 kbit/s `audio_param` gives any 5.1), else the planned `audio_param`.
pub(super) fn full_audio_rate(plan: &Plan) -> i64 {
    plan.audio.as_ref().filter(|_| plan.audio_codec.is_none()).and_then(|a| a.bit_rate).filter(|b| *b > 0).unwrap_or(plan.audio_param)
}

/// The video rate `cap` leaves beside `audio` bit/s, at least half the cap.
pub(super) fn video_share(audio: i64, cap: i64) -> i64 {
    (cap - audio).max(cap / 2)
}

/// Whether a track is HE-AAC (v1 or v2). Such a track is copied at every rung: it is never re-encoded (`low_audio`).
pub(super) fn is_he_aac(track: Option<&MediaStream>) -> bool {
    track.and_then(|t| t.profile.as_deref()).is_some_and(|p| p.to_ascii_uppercase().contains("HE"))
}

/// The audio a picture under 720p keeps: the codec, channel count and sample rate it plays at full rate, at a lower bitrate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LowAudio {
    pub(super) codec: &'static str,
    pub(super) channels: Option<i64>,
    pub(super) sample_rate: Option<i64>,
    pub(super) bitrate: i64,
}

/// The audio a picture under 720p is compressed to under the total `cap`, in the format `plan` plays at full rate
/// (`plan.audio_out`). None when that format is not one of those below, when it holds more channels than its codec does, or
/// when its bitrate is not lower than the full rate: the audio then stays as it is at full rate.
pub(super) fn low_audio(plan: &Plan, cap: i64) -> Option<LowAudio> {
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
    if codec == "aac" && plan.audio_codec.is_none() && is_he_aac(source) {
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
    Some(LowAudio {
        codec,
        channels: Some(channels),
        sample_rate: plan.sample_rate.or(source.and_then(|a| a.sample_rate)),
        bitrate,
    })
}

/// The video rate a total `cap` leaves, and whether the audio is compressed for it. The audio keeps its planned rate while the
/// picture that leaves is 720p or more (`HD_VIDEO_RATE`). Under 720p it drops to `low_audio`'s bitrate in the same format, and
/// the video takes the rest; a format `low_audio` cannot compress keeps its planned rate and the video takes the cap less it.
pub(super) fn capped_share(plan: &Plan, cap: i64) -> (i64, bool) {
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
pub(super) fn lowered_output(o: &Output, plan: &Plan, cap: i64, exact: bool) -> Output {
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

/// The picture a capped video rate sizes to, at the source's aspect (16:9 when unknown): 426, 640, 854 or 1280 wide, clamped to
/// the maximum. 1280 holds up to 3 Mbit/s: the planner boosts a rate up to there (`scale_bitrate`), so it could size a picture
/// bigger than this one. Past 3 Mbit/s it is 1280 while the un-boosted `normalize` at `fps` gives 1280 or less, else None, where
/// the planner's `normalize` sizes it. The picture never shrinks as the rate rises, at any frame rate.
pub(super) fn capped_size(video: i64, source: Option<(i64, i64)>, max: (Option<i64>, Option<i64>), fps: Option<f64>) -> Option<(i64, i64)> {
    let width = match video {
        ..450_000 => 426,
        450_000..800_000 => 640,
        800_000..HD_VIDEO_RATE => 854,
        HD_VIDEO_RATE..=3_000_000 => 1280,
        _ => match normalize(video, None, None, fps).0 {
            Some(width) if width <= 1280 => 1280,
            _ => return None,
        },
    };
    Some(resize(source.unwrap_or((1920, 1080)), (Some(width), None), max))
}

/// `ResolutionNormalizer.Normalize`: the widest size the h264 rate serves well at 30 fps. The source's size is no bound: the
/// encoder's scale takes the smaller of the source and the size, so a picture is never scaled up.
pub(super) fn normalize(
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
pub(super) fn resize(size: (i64, i64), asked: (Option<i64>, Option<i64>), max: (Option<i64>, Option<i64>)) -> (i64, i64) {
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
