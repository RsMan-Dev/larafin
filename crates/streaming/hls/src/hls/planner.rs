use larafin_db::{Item, MediaStream};
use larafin_link::Links;

use super::output::Output;
use super::settings::planned;
use crate::translate::{capped_share, lowered_output, rung_size};

pub(crate) const HARDWARE_FAILED: &str = "hls.hardware-failed";

/// The ffmpeg settings an `Output` comes to for one file; its `Debug` form names the cached segments.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub(crate) copy_video: bool,
    /// Cut on the file's key frames: a copy, or the transcode that takes over a copy's playlist once the device is capped
    /// (`args::cut_run`), so that its segments start where the copy's did.
    pub(crate) keyed: bool,
    pub(crate) hevc: bool,
    pub(crate) fmp4: bool,
    /// `-mpegts_m2ts_mode 1`: the TS segments carry 2M2TS timestamps, asked by the client.
    pub(crate) m2ts: bool,
    /// The largest picture the stream may come to, when it is past 1080p and past this plan's: the player opens its decoder for it.
    pub(crate) opening: Option<(i64, i64)>,
    /// The wanted length of a segment, in milliseconds.
    pub(crate) segment_ms: i64,
    /// `Width` and `Height` asked with the source's size known: the scale stretches to them.
    pub(crate) exact: bool,
    /// `MaxWidth` and `MaxHeight` once `ResolutionNormalizer` fitted them to the bitrate.
    pub(crate) width: Option<i64>,
    pub(crate) height: Option<i64>,
    pub(crate) video_bitrate: Option<i64>,
    pub(crate) video: crate::hardware::Video,
    /// The subtitle track drawn on the video, and its rank among the file's subtitle tracks.
    pub(crate) burn: Option<(MediaStream, usize)>,
    pub(crate) audio: Option<MediaStream>,
    pub(crate) audio_map: String,
    /// The video stream as ffmpeg maps it, as Jellyfin's `GetMapArgs`: `0:{index}`.
    pub(crate) video_map: String,
    /// The audio encoder, none when the track is copied.
    pub(crate) audio_codec: Option<&'static str>,
    pub(crate) channels: Option<i64>,
    pub(crate) audio_bitrate: Option<i64>,
    pub(crate) sample_rate: Option<i64>,
    /// `ActualOutputAudioCodec`: the source codec when copied.
    pub(crate) audio_out: String,
    /// `GetAudioBitrateParam`, even when the track is copied, for the master playlist's BANDWIDTH.
    pub(crate) audio_param: i64,
    /// The source video's frame rate, which the key frames of a continuous run are counted on.
    pub(crate) fps: Option<f64>,
}

/// One segment: its span on the file's timeline, where ffmpeg seeks for it, and for a copied video its count of packets.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) struct Cut {
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) seek: f64,
    pub(crate) packets: usize,
    /// How far past `start` the run's first packet really is (a Matroska file's first frame sits at 0.010 s): ffmpeg counts its cuts from it.
    pub(crate) lead: f64,
}

/// `planned`, under the device's limit (`Links::limit`: the rung the ABR holds, else the stall cap). A rung is planned
/// exactly, above the URL's video rate too: a transcode at the rung's rate; a copy stays a copy while its rate fits. Under
/// a stall cap, the lower bitrate sizes the picture down with it, the least visible loss first. A copied H.264 video in
/// MPEG-TS above the limit turns into an H.264 transcode cut on the same key frames (`keyed`), so the playlist the player
/// holds stays right and the next segment already comes lighter. Any other copy, and an fMP4 stream, keeps its plan: the
/// player starts it again at the capped rate (`in_place`).
pub(crate) fn plan(links: &Links, item: &Item, o: &Output, options: &crate::hardware::Options) -> Plan {
    plan_with(links, item, o, options, true)
}

/// `plan` for a playlist GET: the same plan, which holds nothing (no picture size, rate or watch moves), so the GET starts
/// no stream state; the segment request that follows settles it.
pub(crate) fn plan_view(links: &Links, item: &Item, o: &Output, options: &crate::hardware::Options) -> Plan {
    plan_with(links, item, o, options, false)
}

/// `plan`, settling the device's held size, rate and watch rate only when `settle` (a segment request).
fn plan_with(links: &Links, item: &Item, o: &Output, options: &crate::hardware::Options, settle: bool) -> Plan {
    let plan = planned(item, o, options);
    let Some(device) = o.device_id.as_deref() else {
        return plan;
    };
    let Some(cap) = links.limit(device) else {
        return plan;
    };
    // The ABR's rung: planned at exactly its rate, whether the URL asked more or less.
    let exact = links.rung(device).is_some();
    let video = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    if plan.fmp4 || video.is_none() || (plan.copy_video && o.force_copy) {
        return plan;
    }
    let (video_cap, _) = capped_share(&plan, cap);
    // A copy's video rate, when its probe kept none: the file's rate less the audio.
    let copied = || {
        let media = item.media_data()?;
        video.and_then(|v| v.bit_rate).or(larafin_item_resources::container_bitrate(item, media).map(|b| b - plan.audio_param))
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
        // A size the rate permits is taken once it stood `Links::held_size`'s 10 s: the picture keeps through a swing,
        // at every size, as the ladder announces it.
        let size = rung_size(o, source, &lower);
        let (w, h) = if settle { links.held_size(device, size) } else { links.held_size_peek(device, size) };
        // A rung's small step keeps the rate the transcode runs at, so its ffmpeg job is not restarted (`Links::video_rate`).
        if exact {
            let rate = if settle {
                links.video_rate(device, video_cap, (w, h))
            } else {
                links.video_rate_peek(device, video_cap, (w, h))
            };
            if rate != video_cap {
                lowered.video_bit_rate = Some(rate);
                lower = planned(item, &lowered, options);
            }
        }
        lower.width = Some(w);
        lower.height = Some(h);
    }
    if plan.copy_video {
        lower.keyed = true;
        lower.segment_ms = plan.segment_ms;
    }
    if let Some(rate) = lower.video_bitrate
        && settle
    {
        links.rate_changed(device, rate + lower.audio_param);
    }
    lower
}

/// Whether `plan`'s stream can take a cap on its next segment. A copied H.264 video in MPEG-TS turns into a `keyed` H.264
/// transcode, which the player decodes as the same stream. Not another copy: the player cannot change codec without a
/// discontinuity its playlist does not have (the picture freezes), and HEVC does not encode in real time in software
/// (0.6x at 480p on a 22-core Xeon). Nor an fMP4 stream, its header fixes codec and size. Those restart (`larafin_link::Verdict`).
pub(crate) fn in_place(item: &Item, plan: &Plan) -> bool {
    let codec = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video")).and_then(|v| v.codec.as_deref());
    !plan.fmp4 && (!plan.copy_video || (codec == Some("h264") && !plan.hevc))
}
