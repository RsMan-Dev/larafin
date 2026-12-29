use larafin_db::{Item, MediaStream};

use super::output::Output;
use super::planner::{Plan, in_place};
#[cfg(test)]
use crate::translate::normalize;

/// The total rate a device takes at most when it asked for no max of its own: the theoretical maximum players send. The URL's
/// rate may be a stall cap PlaybackInfo lowered, so it does not bound the ladder.
const DEFAULT_CLIENT_MAX: i64 = 50_000_000;

/// The slack over the source's equal-quality rate the ladder may climb to: 10 %, which compensates the losses of the
/// transcode (the codec's rate at equal quality is only an estimate, and the rung's segments run a little over it).
const CEILING_SLACK: f64 = 1.1;

/// The highest total rate (video at the client's max, audio on top) the ABR may pick for `o`'s stream, never above the
/// source's rate at H.264's equal quality (`CEILING_SLACK` over it); None when the stream is not adapted: no video, no
/// client max, a fMP4 stream, a forced copy, or a copy that cannot take a cap in place (`in_place`). `base` is `planned` for `o`.
pub(crate) fn ceiling(item: &Item, o: &Output, base: &Plan) -> Option<i64> {
    let video = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"))?;
    if base.fmp4 || o.force_copy || (base.copy_video && !in_place(item, base)) {
        return None;
    }
    // The client's own max, from the URL. Without one, a URL with no rate is not adapted, and a URL's rate, which may be a
    // stall cap PlaybackInfo lowered, does not bound the ladder.
    let asked = match o.client_max_bitrate.filter(|max| *max > 0) {
        Some(total) => total,
        None => {
            o.video_bit_rate?;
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

/// `GetVideoBitrateParamValue`: no more than the source gives, scaled up for 8-bit output of a deeper source, low
/// rates and less efficient codecs, at most 400 Mbit/s.
pub(crate) fn video_bitrate(asked: i64, source: Option<&MediaStream>, hevc: bool) -> i64 {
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
pub(crate) fn scale_bitrate(bitrate: i64, input: Option<&str>, output: &str) -> i64 {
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

/// `GetAudioBitrateParam`: 640k from 5.1 up, else 128k a channel, never above what was asked.
pub(crate) fn audio_bitrate(asked: Option<i64>, input: i64, output: i64) -> i64 {
    let asked = asked.unwrap_or(i64::MAX);
    match (input, output) {
        (6.., 6.. | 0) => 640_000.min(asked),
        (1.., 1..) => (output * 128_000).min(asked),
        (1.., _) => (input * 128_000).min(asked),
        _ => 384_000.min(asked),
    }
}

#[cfg(test)]
mod tests {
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
        let source = larafin_db::MediaStream {
            codec: Some("h264".into()),
            bit_rate: Some(6_000_000),
            bit_depth: Some(10),
            ..Default::default()
        };
        assert_eq!(super::video_bitrate(10_000_000, Some(&source), false), 7_200_000);
        let eight = larafin_db::MediaStream {
            bit_depth: Some(8),
            ..source
        };
        assert_eq!(super::video_bitrate(10_000_000, Some(&eight), false), 6_000_000);
        assert_eq!(super::video_bitrate(900_000_000, None, false), 400_000_000);
    }
}
