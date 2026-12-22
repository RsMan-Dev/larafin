//! Comfort resolution: the highest standard height a bitrate carries at a usable quality, from bits per pixel (design 11.5 in
//! scratchpad `hybrid-design.md`). A codec that needs fewer bits for the same quality keeps a higher height at the same
//! bitrate. The order of degradation (lower the bitrate at a constant height, then the height) belongs to the caller: see
//! `bitrate_floor`.

/// A video codec of a rendition. The efficiency is the bitrate factor against H.264 at equal quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Vp9,
    Av1,
}

impl Codec {
    /// H.264 bits over this codec's bits at equal quality (design 11.5).
    ///
    /// - H.264 = 1.0, the reference.
    /// - HEVC = 1.33: Apple's HLS Authoring Specification, 1080p rows (H.264 6000 kbit/s, HEVC 4500 kbit/s). The literature
    ///   gives 40 to 60 % savings (1.7 to 2.5); the conservative figure, Apple's own, is kept.
    /// - VP9 = 1.34: derived from Meta's 2018 AV1 article: AV1 is 50 % below x264 and 32.9 % below libvpx-VP9, so VP9 needs
    ///   0.5 / 0.671 = 0.745 of x264's bits. Bultje (2015, SSIM) finds VP9 about 49 % below x264 (factor 2.0): a conflict,
    ///   the low figure is kept. To be measured if a decision depends on it.
    /// - AV1 = 2.0: Meta (2018), 50 % below x264 main (BD-rate, PSNR), a lab figure with a tuned AV1 encoder.
    pub fn efficiency(self) -> f64 {
        match self {
            Codec::H264 => 1.0,
            Codec::Hevc => 1.33,
            Codec::Vp9 => 1.34,
            Codec::Av1 => 2.0,
        }
    }
}

/// The standard heights, ascending, each with its threshold in bits per pixel per frame in H.264 units (at 30 fps).
///
/// - 360, 432, 540, 720, 1080: the switch-points of Apple's H.264 table at 30 fps (the lowest bitrate of each height):
///   640x360 at 365 kbit/s = 0.0528; 768x432 at 730 kbit/s = 0.0733; 960x540 at 2000 kbit/s = 0.1286; 1280x720 at 3000 kbit/s
///   = 0.1085; 1920x1080 at 6000 kbit/s = 0.0964. The table is not monotone in bits per pixel: a resolution is kept as the
///   highest one that clears its own threshold, which keeps the choice monotone in the bitrate.
/// - 1440 and 2160: HYPOTHESES, derived from Apple's HEVC table (the single or lowest row, 2560x1440 at 8100 kbit/s = 0.0732,
///   3840x2160 at 11600 kbit/s = 0.0466) times the HEVC factor 1.33. Apple gives no H.264 row for these heights.
const THRESHOLDS: [(u32, f64); 7] = [
    (360, 0.0528),
    (432, 0.0733),
    (540, 0.1286),
    (720, 0.1085),
    (1080, 0.0964),
    (1440, 0.0974),
    (2160, 0.0620),
];

/// A height is kept upward only with this much bits per pixel above its threshold (design 11.5): the hysteresis that stops a
/// rendition from flapping at a threshold.
const HYSTERESIS: f64 = 1.15;

/// The width of `height` at the source's aspect ratio, rounded to an even number of pixels.
fn width_of(height: u32, source_w: u32, source_h: u32) -> u32 {
    let w = (f64::from(height) * f64::from(source_w) / f64::from(source_h)).round() as u32;
    w - w % 2
}

/// The bitrate, bit/s, under which `height` is no longer kept at `fps` with `codec` (design 11.5): its threshold, scaled by the
/// pixels and frames, over the codec's factor.
pub fn bitrate_floor(width: u32, height: u32, fps: f64, codec: Codec) -> f64 {
    let threshold = THRESHOLDS.iter().find(|(h, _)| *h == height).map_or(0.0, |(_, t)| *t);
    threshold * f64::from(width) * f64::from(height) * fps / codec.efficiency()
}

/// The resolution (width, height) for a bitrate, bit/s: the highest standard height at or under the source's whose bits per
/// pixel per frame (bitrate × the codec's efficiency, over the pixels and the frames) clears its threshold. A height above the
/// one `current` holds is kept only if it clears its threshold by `HYSTERESIS`. A source under the lowest standard height is
/// kept as it is.
pub fn resolution_for(
    bitrate_bps: f64,
    codec: Codec,
    source_w: u32,
    source_h: u32,
    fps: f64,
    current: Option<(u32, u32)>,
) -> (u32, u32) {
    let heights: Vec<u32> = THRESHOLDS.iter().map(|(h, _)| *h).filter(|h| *h <= source_h).collect();
    if source_w == 0 || source_h == 0 || fps <= 0.0 || heights.is_empty() {
        return (source_w, source_h);
    }
    let bits = bitrate_bps.max(0.0) * codec.efficiency();
    let clears = |h: u32, margin: f64| -> bool {
        let threshold = THRESHOLDS.iter().find(|(x, _)| *x == h).map_or(f64::INFINITY, |(_, t)| *t);
        let pixels = f64::from(width_of(h, source_w, source_h)) * f64::from(h) * fps;
        bits / pixels >= threshold * margin
    };
    let mut chosen = heights.iter().copied().filter(|&h| clears(h, 1.0)).max().unwrap_or(heights[0]);
    if let Some((_, held)) = current {
        // A height above the one held must clear its threshold by the hysteresis; else the one held stands (under the source).
        if chosen > held && !clears(chosen, HYSTERESIS) {
            chosen = heights.iter().copied().filter(|&h| h <= held).max().unwrap_or(heights[0]);
        }
    }
    (width_of(chosen, source_w, source_h), chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MBIT: f64 = 1e6;

    fn height(bitrate: f64, codec: Codec, source: (u32, u32), fps: f64) -> u32 {
        resolution_for(bitrate, codec, source.0, source.1, fps, None).1
    }

    #[test]
    fn the_height_is_monotone_in_the_bitrate() {
        for (source, fps) in [((1920, 1080), 30.0), ((3840, 2160), 60.0), ((1440, 1080), 25.0)] {
            for codec in [Codec::H264, Codec::Hevc, Codec::Vp9, Codec::Av1] {
                let mut last = 0;
                for step in 0..=600 {
                    let h = height(step as f64 * 0.05 * MBIT, codec, source, fps);
                    assert!(h >= last, "{codec:?} {source:?} {fps} fps: height fell from {last} to {h} at step {step}");
                    last = h;
                }
            }
        }
    }

    #[test]
    fn the_height_never_passes_the_source() {
        assert_eq!(height(50.0 * MBIT, Codec::H264, (1280, 720), 30.0), 720);
        assert_eq!(resolution_for(50.0 * MBIT, Codec::Av1, 1280, 720, 30.0, None), (1280, 720));
        // A 4:3 source keeps its aspect: 1440x1080 at 720 is 960 wide.
        assert_eq!(resolution_for(50.0 * MBIT, Codec::H264, 1440, 1080, 30.0, None), (1440, 1080));
        assert_eq!(resolution_for(2.0 * MBIT, Codec::H264, 1440, 1080, 30.0, None).0 % 2, 0);
    }

    #[test]
    fn a_source_under_the_lowest_height_is_kept() {
        assert_eq!(resolution_for(0.5 * MBIT, Codec::H264, 320, 240, 15.0, None), (320, 240));
    }

    #[test]
    fn the_thresholds_give_the_apple_rows_for_h264() {
        // Apple's H.264 switch-points: 3 Mbit/s is 720p, 6 Mbit/s is 1080p, 2 Mbit/s is 540p.
        assert_eq!(height(3.0 * MBIT, Codec::H264, (1920, 1080), 30.0), 720);
        assert_eq!(height(6.0 * MBIT, Codec::H264, (1920, 1080), 30.0), 1080);
        assert_eq!(height(2.0 * MBIT, Codec::H264, (1920, 1080), 30.0), 540);
    }

    #[test]
    fn a_more_efficient_codec_keeps_a_height_at_least_as_high() {
        for step in 0..=400 {
            let b = step as f64 * 0.1 * MBIT;
            let h264 = height(b, Codec::H264, (1920, 1080), 30.0);
            let hevc = height(b, Codec::Hevc, (1920, 1080), 30.0);
            let av1 = height(b, Codec::Av1, (1920, 1080), 30.0);
            assert!(hevc >= h264, "HEVC {hevc} < H.264 {h264} at {b}");
            assert!(av1 >= hevc, "AV1 {av1} < HEVC {hevc} at {b}");
        }
    }

    #[test]
    fn the_hysteresis_holds_a_height_until_the_threshold_is_cleared_by_fifteen_percent() {
        // 1080p needs 6.0 Mbit/s of H.264 at 30 fps. At 6.2 Mbit/s a rendition held at 720p stays there; at 7.0 it moves up.
        let source = (1920, 1080);
        let held_720 = Some((1280, 720));
        assert_eq!(resolution_for(6.2 * MBIT, Codec::H264, source.0, source.1, 30.0, held_720), (1280, 720));
        assert_eq!(resolution_for(7.0 * MBIT, Codec::H264, source.0, source.1, 30.0, held_720), (1920, 1080));
        // Going down needs no hysteresis: at 5.9 Mbit/s the 1080p rendition falls to 720p at once.
        let held_1080 = Some((1920, 1080));
        assert_eq!(resolution_for(5.9 * MBIT, Codec::H264, source.0, source.1, 30.0, held_1080), (1280, 720));
    }

    #[test]
    fn the_bitrate_floor_keeps_its_height() {
        // At the floor of 1080p (H.264, 30 fps), the height is still kept; a little under, it is not.
        let floor = bitrate_floor(1920, 1080, 30.0, Codec::H264);
        assert_eq!(height(floor * 1.001, Codec::H264, (1920, 1080), 30.0), 1080);
        assert_eq!(height(floor * 0.99, Codec::H264, (1920, 1080), 30.0), 720);
    }
}
