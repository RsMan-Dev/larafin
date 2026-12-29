//! Translates a rate into what the stream plays at: the picture's size (`capped_size`, `normalize`, `resize`, `width_at`), the
//! rungs the master playlist announces (`ladder`), and the audio a picture under 720p keeps (`low_audio`, `capped_share`,
//! `lowered_output`). Pure: no device state, no cache. The rate comes from the ABR (`larafin_abr`) or the planner.

use crate::hls::{Output, Plan, ceiling, planned, scale_bitrate};
use larafin_db::{Item, MediaStream};

/// The video rate `capped_size` sizes to 1280 wide: below it the picture is under 720p.
pub(crate) const HD_VIDEO_RATE: i64 = 1_400_000;

/// Under 720p, stereo AAC, MP3 and Opus keep their format at 128 kbit/s.
pub(crate) const LOW_RATE_STEREO: i64 = 128_000;

/// Under 720p, stereo AC-3 and E-AC-3 keep their format at 192 kbit/s.
pub(crate) const LOW_RATE_AC3_STEREO: i64 = 192_000;

/// Under 720p, 3 to 6 channels keep their format at 256 kbit/s.
pub(crate) const LOW_RATE_SURROUND: i64 = 256_000;

/// Under 720p with a cap under `TIGHT_CAP`, 3 channels and more keep their format at 192 kbit/s: the picture needs the room.
pub(crate) const LOW_RATE_SURROUND_TIGHT: i64 = 192_000;

/// The cap under which the surround audio drops to `LOW_RATE_SURROUND_TIGHT`.
pub(crate) const TIGHT_CAP: i64 = 600_000;

/// The least picture a compressed audio leaves under a cap: 100 kbit/s.
pub(crate) const MIN_VIDEO: i64 = 100_000;

/// Under 720p, 7 or 8 channels of AAC keep their format at 320 kbit/s.
pub(crate) const LOW_RATE_AAC_7_1: i64 = 320_000;

/// The picture sizes the ABR can reach for `o`'s stream, ascending, each with the lowest total rate (bit/s, audio included, as
/// the rungs are) that produces it. A master playlist announces them all: a device opens its decoder at the sizes it is told
/// of, and fails on a larger one mid-stream. Empty when the stream is not adapted (`ceiling`). Planned as `plan` plans a cap,
/// without its `network` calls (the rung's held size and rate).
pub(crate) fn ladder(item: &Item, o: &Output, options: &crate::hardware::Options) -> Vec<(i64, (i64, i64))> {
    let base = planned(item, o, options);
    let Some(top) = ceiling(item, o, &base) else {
        return Vec::new();
    };
    let Some(source) = source_size(item) else {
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
pub(crate) fn rung_size(o: &Output, source: (i64, i64), planned: &Plan) -> (i64, i64) {
    let max = picture_max(o, Some(source), planned.hevc);
    let capped = match planned.video_bitrate {
        Some(video) if o.width.is_none() && o.height.is_none() => capped_size(video, Some(source), max, o.max_framerate.or(o.framerate)),
        _ => None,
    };
    capped.unwrap_or_else(|| resize(source, (None, None), (planned.width, planned.height)))
}

/// The picture's size bound for an encoded video: an encoded H.264 picture takes the level's bound (`encoded_max`), an HEVC one
/// its asked maximum alone (the H.264 level does not describe it).
pub(crate) fn picture_max(o: &Output, source: Option<(i64, i64)>, hevc: bool) -> (Option<i64>, Option<i64>) {
    if hevc { (o.max_width, o.max_height) } else { encoded_max(o, source) }
}

/// The size of the video source of `item`, when its probe read one.
pub(crate) fn source_size(item: &Item) -> Option<(i64, i64)> {
    item.media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"))
        .and_then(|v| v.width.zip(v.height))
}

/// The largest frame of each H.264 level in macroblocks (MaxFS), by `level_idc` (9 is level 1b, 10 is level 1): Table A-1 of the
/// H.264 standard, as FFmpeg's libavcodec/h264_levels.c has it.
const MAX_FRAME_MACROBLOCKS: [(i64, i64); 20] = [
    (9, 99),
    (10, 99),
    (11, 396),
    (12, 396),
    (13, 396),
    (20, 396),
    (21, 792),
    (22, 1620),
    (30, 1620),
    (31, 3600),
    (32, 5120),
    (40, 8192),
    (41, 8192),
    (42, 8704),
    (50, 22080),
    (51, 36864),
    (52, 36864),
    (60, 139264),
    (61, 139264),
    (62, 139264),
];

/// The largest frame of H.264 `level` (`level_idc`), in macroblocks: that of the greatest known level at or below it. None below
/// level 1b, which no stream declares.
fn max_frame_macroblocks(level: i64) -> Option<i64> {
    MAX_FRAME_MACROBLOCKS.iter().rev().find(|(known, _)| *known <= level).map(|(_, mbs)| *mbs)
}

/// The macroblocks of a `w`x`h` frame: each side rounded up to whole macroblocks of 16 pixels.
fn frame_macroblocks(w: i64, h: i64) -> i64 {
    (w + 15) / 16 * ((h + 15) / 16)
}

/// The largest frame the device's `h264-level` allows, in macroblocks. None when no level is declared or it is not a known one.
fn h264_level_macroblocks(o: &Output) -> Option<i64> {
    o.h264_level
        .as_deref()
        .and_then(|l| l.trim().parse::<i64>().ok())
        .filter(|l| *l > 0)
        .and_then(max_frame_macroblocks)
}

/// The picture of a device that declares neither a size nor a level: it is served as a 4K one, by the owner's choice.
const UNDECLARED: (i64, i64) = (3840, 2160);

/// The size bound of an encoded H.264 picture: `o`'s maximum, lowered until a picture of the source's aspect (16:9 when unknown)
/// fits the frame of the level the device declared, even, as large as the frame allows. `UNDECLARED` for a device that says
/// nothing. Unchanged when the source fits already.
pub(crate) fn encoded_max(o: &Output, source: Option<(i64, i64)>) -> (Option<i64>, Option<i64>) {
    let max = (o.max_width, o.max_height);
    let Some(mbs) = h264_level_macroblocks(o) else {
        let past = source.is_some_and(|(w, h)| w > UNDECLARED.0 || h > UNDECLARED.1);
        return if max == (None, None) && past { (Some(UNDECLARED.0), Some(UNDECLARED.1)) } else { max };
    };
    if source.is_some_and(|(w, h)| frame_macroblocks(w, h) <= mbs) {
        return max;
    }
    let (fit_w, fit_h) = fit_frame(mbs, source.filter(|(w, h)| w * h > 0).unwrap_or((16, 9)));
    (Some(max.0.map_or(fit_w, |m| m.min(fit_w))), Some(max.1.map_or(fit_h, |m| m.min(fit_h))))
}

/// The largest even size of `aspect` whose frame holds `mbs` macroblocks: the width its pixels allow (256 a macroblock), then
/// narrowed until the rounded-up macroblocks fit.
fn fit_frame(mbs: i64, (aw, ah): (i64, i64)) -> (i64, i64) {
    let mut w = (((mbs * 256) as f64 * aw as f64 / ah as f64).sqrt() as i64) & !1;
    loop {
        let h = (w * ah / aw) & !1;
        if w <= 2 || frame_macroblocks(w, h) <= mbs {
            return (w, h);
        }
        w -= 2;
    }
}

/// The video rate a total `cap` leaves the video: the audio keeps its full rate (`full_audio_rate`), the video takes the rest,
/// but at least half.
pub(crate) fn capped_video_rate(plan: &Plan, cap: i64) -> i64 {
    video_share(full_audio_rate(plan), cap)
}

/// The rate the audio plays at in full: a copied track's source rate when it is known (a 5.1 copy may be 192 kbit/s, not
/// the 640 kbit/s `audio_param` gives any 5.1), else the planned `audio_param`.
pub(crate) fn full_audio_rate(plan: &Plan) -> i64 {
    plan.audio.as_ref().filter(|_| plan.audio_codec.is_none()).and_then(|a| a.bit_rate).filter(|b| *b > 0).unwrap_or(plan.audio_param)
}

/// The video rate `cap` leaves beside `audio` bit/s, at least half the cap.
pub(crate) fn video_share(audio: i64, cap: i64) -> i64 {
    (cap - audio).max(cap / 2)
}

/// Whether a track is HE-AAC (v1 or v2). Such a track is copied at every rung: it is never re-encoded (`low_audio`).
pub(crate) fn is_he_aac(track: Option<&MediaStream>) -> bool {
    track.and_then(|t| t.profile.as_deref()).is_some_and(|p| p.to_ascii_uppercase().contains("HE"))
}

/// The audio a picture under 720p keeps: the codec, channel count and sample rate it plays at full rate, at a lower bitrate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LowAudio {
    pub(crate) codec: &'static str,
    pub(crate) channels: Option<i64>,
    pub(crate) sample_rate: Option<i64>,
    pub(crate) bitrate: i64,
}

/// The audio a picture under 720p is compressed to under the total `cap`, in the format `plan` plays at full rate
/// (`plan.audio_out`). None when that format is not one of those below, when it holds more channels than its codec does, or
/// when its bitrate is not lower than the full rate: the audio then stays as it is at full rate.
pub(crate) fn low_audio(plan: &Plan, cap: i64) -> Option<LowAudio> {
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
pub(crate) fn capped_share(plan: &Plan, cap: i64) -> (i64, bool) {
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
pub(crate) fn lowered_output(o: &Output, plan: &Plan, cap: i64, exact: bool) -> Output {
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
pub(crate) fn width_at(o: &Output, source: Option<(i64, i64)>, hevc: bool, rate: i64) -> Option<i64> {
    if o.width.is_some() || o.height.is_some() {
        return None;
    }
    let (max_width, max_height) = picture_max(o, source, hevc);
    let fps = o.max_framerate.or(o.framerate);
    // `rate` is the video rate (the ABR's closure takes the audio off first): the capped picture sizes it as `plan` does.
    if let Some((w, _)) = capped_size(rate, None, (max_width, max_height), fps) {
        return Some(w);
    }
    normalize(scale_bitrate(rate, Some("h264"), "h264"), max_width, max_height, fps).0
}

/// The picture a capped video rate sizes to, at the source's aspect (16:9 when unknown): 426, 640, 854 or 1280 wide, clamped to
/// the maximum. 1280 holds up to 3 Mbit/s: the planner boosts a rate up to there (`scale_bitrate`), so it could size a picture
/// bigger than this one. Past 3 Mbit/s it is 1280 while the un-boosted `normalize` at `fps` gives 1280 or less, else None, where
/// the planner's `normalize` sizes it. The picture never shrinks as the rate rises, at any frame rate.
pub(crate) fn capped_size(video: i64, source: Option<(i64, i64)>, max: (Option<i64>, Option<i64>), fps: Option<f64>) -> Option<(i64, i64)> {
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
pub(crate) fn normalize(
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
pub(crate) fn resize(size: (i64, i64), asked: (Option<i64>, Option<i64>), max: (Option<i64>, Option<i64>)) -> (i64, i64) {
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

#[cfg(test)]
mod tests {
    use crate::hls::fixtures::{media_of, source};

    /// A software transcode's plan, its audio planned at `audio_param` bit/s.
    fn planned_with_audio(audio_param: i64) -> crate::hls::Plan {
        crate::hls::Plan {
            copy_video: false,
            keyed: false,
            hevc: false,
            fmp4: false,
            m2ts: false,
            opening: None,
            segment_ms: 0,
            exact: false,
            width: None,
            height: None,
            video_bitrate: None,
            video: crate::hardware::Video::software(false),
            burn: None,
            audio: None,
            audio_map: String::new(),
            video_map: String::new(),
            audio_codec: None,
            channels: None,
            audio_bitrate: None,
            sample_rate: None,
            audio_out: String::new(),
            audio_param,
            fps: None,
        }
    }

    /// For each total rate the video rate, the width `plan` sizes and whether the audio is compressed, with the audio planned
    /// at 128 kbit/s: the video takes the rest, at least half the total. The format is unknown here (no `audio_out`), so
    /// `low_audio` cannot lower it and nothing is compressed under 720p; the video is the same as a compressed one's would be,
    /// since 128 kbit/s stays the planned audio. The compression itself is pinned by the `a_cap_under_720p_*` tests. Above
    /// 2.8 Mbit/s the picture comes from `normalize`.
    #[test]
    fn the_capped_table_sizes_each_total_as_the_planner_does() {
        use super::{capped_share, normalize};
        use super::capped_size;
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

    /// The picture never shrinks as the rate rises, at any frame rate, over every rung the ABR can take. Past the table's top
    /// the width is the source's own, so no table width reads as the widest.
    #[test]
    fn the_picture_never_shrinks_as_the_rate_rises() {
        for fps in [23.976, 25.0, 30.0, 50.0, 60.0] {
            let o = crate::hls::Output { framerate: Some(fps), ..Default::default() };
            let mut last = 0;
            for rung in (0..=larafin_abr::index_under(50_000_000)).map(larafin_abr::rate) {
                let width = super::width_at(&o, None, false, rung).unwrap_or(i64::MAX);
                assert!(width >= last, "fps {fps}: width {width} at {rung} after {last}");
                last = width;
            }
        }
    }

    /// Under a cap under 600 kbit/s surround drops to 192 kbit/s, from 600 kbit/s AC-3 is at 256 and AAC 7.1 at 320.
    #[test]
    fn surround_drops_to_192_under_600_kbit_s() {
        let ac3 = crate::hls::Plan { audio_out: "ac3".to_owned(), audio: Some(source("ac3", 6, 48_000)), ..planned_with_audio(640_000) };
        assert_eq!(super::low_audio(&ac3, 599_999).map(|l| l.bitrate), Some(192_000));
        assert_eq!(super::low_audio(&ac3, 600_000).map(|l| l.bitrate), Some(256_000));
        let aac71 = crate::hls::Plan { audio_out: "aac".to_owned(), audio: Some(source("aac", 8, 48_000)), ..planned_with_audio(640_000) };
        assert_eq!(super::low_audio(&aac71, 300_000).map(|l| l.bitrate), Some(192_000));
        assert_eq!(super::low_audio(&aac71, 600_000).map(|l| l.bitrate), Some(320_000));
    }

    /// Audio and picture fit every rung from the floor up, for a 5.1 AC-3 copy at 640 kbit/s and an AAC stereo at 384 kbit/s:
    /// the picture takes what the compressed audio leaves, and the audio's codec and channels never change.
    #[test]
    fn audio_and_picture_fit_every_rung_from_the_floor() {
        let rungs: Vec<i64> = (0..=larafin_abr::index_under(5_000_000)).map(larafin_abr::rate).collect();
        let ac3 = crate::hls::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(larafin_db::MediaStream { bit_rate: Some(640_000), ..source("ac3", 6, 48_000) }),
            ..planned_with_audio(640_000)
        };
        let aac = crate::hls::Plan { audio_out: "aac".to_owned(), audio: Some(source("aac", 2, 48_000)), ..planned_with_audio(384_000) };
        let cases = [
            (ac3, crate::hls::Output { audio_bit_rate: Some(640_000), ..Default::default() }, "ac3", 6),
            (aac, crate::hls::Output { audio_bit_rate: Some(384_000), ..Default::default() }, "aac", 2),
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

    /// A cap giving 720p or more keeps the audio asked; only the video takes the cap. Under 720p it is compressed instead
    /// (`a_cap_under_720p_compresses_ac3_surround_in_place`, `a_cap_under_720p_compresses_encoded_aac_stereo`).
    #[test]
    fn a_cap_keeps_the_asked_audio_bitrate() {
        let plan = planned_with_audio(384_000);
        let asked = crate::hls::Output { audio_bit_rate: Some(384_000), ..Default::default() };
        for (cap, video) in [(2_000_000, 1_616_000), (3_000_000, 2_616_000)] {
            let lowered = super::lowered_output(&asked, &plan, cap, true);
            assert_eq!(lowered.audio_bit_rate, Some(384_000), "audio under a cap of {cap}");
            assert_eq!(lowered.audio_codec, None, "codec under a cap of {cap}");
            assert_eq!(lowered.video_bit_rate, Some(video), "video under a cap of {cap}");
        }
    }

    /// Under 720p an AC-3 5.1 copy stays AC-3 5.1 at 256 kbit/s, never copied: the video takes the rest of the cap.
    #[test]
    fn a_cap_under_720p_compresses_ac3_surround_in_place() {
        let plan = crate::hls::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(source("ac3", 6, 48_000)),
            ..planned_with_audio(640_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(640_000), ..Default::default() };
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
        let plan = crate::hls::Plan {
            audio_out: "aac".to_owned(),
            audio_codec: Some("aac"),
            channels: Some(2),
            ..planned_with_audio(384_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(384_000), ..Default::default() };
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
        let plan = crate::hls::Plan {
            audio_out: "truehd".to_owned(),
            audio: Some(source("truehd", 6, 48_000)),
            ..planned_with_audio(1_500_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(1_500_000), ..Default::default() };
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
        let plan = crate::hls::Plan {
            audio_out: "eac3".to_owned(),
            audio: Some(source("eac3", 8, 48_000)),
            ..planned_with_audio(640_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(640_000), ..Default::default() };
        let lowered = super::lowered_output(&asked, &plan, 600_000, true);
        assert_eq!(lowered.audio_codec, None);
        assert_eq!(lowered.audio_bit_rate, Some(640_000));
        assert_eq!(lowered.max_audio_channels, None);
        assert_eq!(lowered.video_bit_rate, Some(super::capped_video_rate(&plan, 600_000)));
    }

    /// An AC-3 stereo copy at 192 kbit/s is not lowered: 192 kbit/s is not below its planned rate.
    #[test]
    fn an_ac3_stereo_copy_at_its_low_rate_is_not_compressed() {
        let plan = crate::hls::Plan {
            audio_out: "ac3".to_owned(),
            audio: Some(source("ac3", 2, 48_000)),
            ..planned_with_audio(192_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(192_000), ..Default::default() };
        let lowered = super::lowered_output(&asked, &plan, 600_000, true);
        assert_eq!(lowered.audio_codec, None);
        assert_eq!(lowered.audio_bit_rate, Some(192_000));
        assert_eq!(lowered.video_bit_rate, Some(super::capped_video_rate(&plan, 600_000)));
    }

    /// A copied track is compared at its source's rate: an E-AC-3 5.1 already at 192 kbit/s stays copied, at 640 it is lowered.
    #[test]
    fn a_copy_is_not_encoded_above_its_source_rate() {
        for (rate, low) in [(192_000, None), (640_000, Some(256_000))] {
            let track = larafin_db::MediaStream { bit_rate: Some(rate), ..source("eac3", 6, 48_000) };
            let plan = crate::hls::Plan { audio_out: "eac3".to_owned(), audio: Some(track), ..planned_with_audio(640_000) };
            assert_eq!(super::low_audio(&plan, 5_000_000).map(|l| l.bitrate), low, "source at {rate}");
        }
    }

    /// An HE-AAC copy is never lowered: it is already light, and no encoder here makes HE-AAC under 720p.
    #[test]
    fn an_he_aac_copy_is_not_lowered() {
        let mut stream = source("aac", 2, 48_000);
        stream.profile = Some("HE-AAC".to_owned());
        let plan = crate::hls::Plan { audio_out: "aac".to_owned(), audio: Some(stream), ..planned_with_audio(256_000) };
        assert_eq!(super::low_audio(&plan, 600_000), None);
    }

    /// Under 720p an E-AC-3 5.1 encoded from TrueHD stays E-AC-3 5.1, at 256 kbit/s.
    #[test]
    fn a_truehd_source_lowered_under_720p_is_eac3_5_1() {
        let media = media_of(vec![source("truehd", 6, 48_000)]);
        let asked = crate::hls::Output { audio_codec: Some("eac3".to_owned()), audio_bit_rate: Some(640_000), ..Default::default() };
        let full = crate::hls::planned_media(Some(&media), &asked, &crate::hardware::Options::default());
        let low = super::low_audio(&full, 600_000).expect("E-AC-3 is reproducible");
        assert_eq!((low.codec, low.channels, low.bitrate), ("eac3", Some(6), 256_000));
        let lower = crate::hls::planned_media(Some(&media), &super::lowered_output(&asked, &full, 600_000, true), &crate::hardware::Options::default());
        assert_eq!((lower.audio_codec, lower.channels, lower.audio_bitrate), (Some("eac3"), Some(6), Some(256_000)));
        assert_eq!(lower.audio_out, "eac3");
    }

    /// A lowered AC-3 5.1 stays AC-3 at 256 kbit/s in `planned`, with the same 6 channels and never copied.
    #[test]
    fn a_lowered_ac3_5_1_plans_as_ac3_at_256_kbit_s() {
        let media = media_of(vec![source("ac3", 6, 48_000)]);
        let asked = crate::hls::Output {
            audio_codec: Some("aac,ac3,eac3".to_owned()),
            audio_bit_rate: Some(640_000),
            ..Default::default()
        };
        let full = crate::hls::planned_media(Some(&media), &asked, &crate::hardware::Options::default());
        assert_eq!(full.audio_codec, None, "copied at full rate");
        let lower = crate::hls::planned_media(Some(&media), &super::lowered_output(&asked, &full, 600_000, true), &crate::hardware::Options::default());
        assert_eq!((lower.audio_codec, lower.channels, lower.audio_bitrate), (Some("ac3"), Some(6), Some(256_000)));
    }

    /// The 720p boundary is the video tier of `capped_size`: with 384 kbit/s of audio, a video of 1.4 Mbit/s keeps it, 1 bit/s
    /// less compresses it, and the compressed video then takes the cap less the lowered 128 kbit/s.
    #[test]
    fn the_720p_boundary_is_the_video_tier() {
        let plan = crate::hls::Plan {
            audio_out: "aac".to_owned(),
            audio_codec: Some("aac"),
            channels: Some(2),
            ..planned_with_audio(384_000)
        };
        let asked = crate::hls::Output { audio_bit_rate: Some(384_000), ..Default::default() };
        let at = super::lowered_output(&asked, &plan, super::HD_VIDEO_RATE + 384_000, true);
        assert_eq!(at.audio_bit_rate, Some(384_000));
        assert_eq!(at.audio_codec, None);
        assert_eq!(at.video_bit_rate, Some(super::HD_VIDEO_RATE));
        let under = super::lowered_output(&asked, &plan, super::HD_VIDEO_RATE + 384_000 - 1, true);
        assert_eq!(under.audio_codec.as_deref(), Some("aac"));
        assert_eq!(under.audio_bit_rate, Some(128_000));
        assert_eq!(under.video_bit_rate, Some(super::HD_VIDEO_RATE + 384_000 - 1 - 128_000));
    }

    /// A 4K H.264 source, encoded (not copied) for a device that declared `level`.
    fn encoded_4k(level: &str, asked: crate::hls::Output) -> (crate::hls::Output, larafin_db::Media) {
        let video = larafin_db::MediaStream {
            kind: "Video".to_owned(),
            codec: Some("h264".to_owned()),
            width: Some(3840),
            height: Some(2160),
            bit_rate: Some(40_000_000),
            ..Default::default()
        };
        let o = crate::hls::Output { h264_level: Some(level.to_owned()), allow_video_stream_copy: Some(false), ..asked };
        (o, media_of(vec![video]))
    }

    /// A device declaring H.264 level 4.1 and no size is never sent past 1080p from a 4K source: not in the plan, nor in any rung
    /// of the ladder (which `ladder` walks as this does, from its `ceiling` up to the top rate).
    #[test]
    fn a_level_41_device_is_never_sent_past_1080p_from_a_4k_source() {
        let options = crate::hardware::Options::default();
        let asked = crate::hls::Output { video_bit_rate: Some(20_000_000), ..Default::default() };
        let (o, media) = encoded_4k("41", asked);
        let plan = crate::hls::planned_media(Some(&media), &o, &options);
        assert_eq!((plan.width, plan.height), (Some(1920), Some(1080)), "the plan");
        let base = crate::hls::planned_media(Some(&media), &o, &options);
        for rate in (0..=larafin_abr::index_under(20_000_000)).map(larafin_abr::rate) {
            let lower = crate::hls::planned_media(Some(&media), &super::lowered_output(&o, &base, rate, true), &options);
            let size = super::rung_size(&o, (3840, 2160), &lower);
            assert!(size.0 <= 1920 && size.1 <= 1080, "rung at {rate}: {size:?}");
        }
    }

    /// The level bound lowers only what the level does not hold: a 4K frame under level 5.2, a 1080p one under 4.1, and a
    /// 4K one for a device that declares nothing, keep their bounds.
    #[test]
    fn the_level_bound_changes_nothing_a_level_holds() {
        let none = crate::hls::Output::default();
        assert_eq!(super::encoded_max(&none, Some((3840, 2160))), (None, None), "nothing declared: a 4K device");
        assert_eq!(super::encoded_max(&none, Some((7680, 4320))), (Some(3840), Some(2160)), "nothing declared: no more than 4K");
        let level52 = crate::hls::Output { h264_level: Some("52".to_owned()), ..Default::default() };
        assert_eq!(super::encoded_max(&level52, Some((3840, 2160))), (None, None), "4K holds in level 5.2");
        let level41 = crate::hls::Output { h264_level: Some("41".to_owned()), ..Default::default() };
        assert_eq!(super::encoded_max(&level41, Some((1920, 1080))), (None, None), "1080p holds in level 4.1");
        let asked = crate::hls::Output { max_width: Some(1280), max_height: Some(720), ..level41.clone() };
        assert_eq!(super::encoded_max(&asked, Some((3840, 2160))), (Some(1280), Some(720)), "a lower asked maximum stays");
    }

    /// A 4K source under level 4.1 is fitted to 1920x1080, and a 2.37:1 one keeps its aspect: the fitted picture is even and holds
    /// the level's 8 192 macroblocks.
    #[test]
    fn the_level_fits_the_picture_at_the_source_aspect() {
        let level41 = crate::hls::Output { h264_level: Some("41".to_owned()), ..Default::default() };
        assert_eq!(super::encoded_max(&level41, Some((3840, 2160))), (Some(1920), Some(1080)));
        let (Some(w), Some(h)) = super::encoded_max(&level41, Some((2560, 1080))) else {
            panic!("a level bound sizes both sides");
        };
        assert!(w % 2 == 0 && h % 2 == 0, "even sides: {w}x{h}");
        assert!(super::frame_macroblocks(w, h) <= 8_192, "holds level 4.1: {w}x{h}");
        assert!((h as f64 - w as f64 * 1080.0 / 2560.0).abs() <= 2.0, "the source's aspect within even rounding: {w}x{h}");
    }
}
