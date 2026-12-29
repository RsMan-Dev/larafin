//! The picture sizes: the size a ladder rung or the current picture announces, and the size ffmpeg's scale makes of it.

/// `DrawingUtils.Resize` with only the maximum sides, as larafin reads no `Width` nor `Height`.
pub(crate) fn resize(width: i64, height: i64, max_width: i64, max_height: i64) -> (i64, i64) {
    let (mut w, mut h) = (width as f64, height as f64);
    if max_height > 0 && (max_height as f64) < h {
        w = (max_height as f64 / h * w).round_ties_even();
        h = max_height as f64;
    }
    if max_width > 0 && (max_width as f64) < w {
        h = (max_width as f64 / w * h).round_ties_even();
        w = max_width as f64;
    }
    (w as i64, h as i64)
}

/// The picture ffmpeg's scale makes of `source` in the box `(w, h)`, with `force_original_aspect_ratio=decrease` and
/// `force_divisible_by=2`: the side the aspect gives is rounded to the nearest even number, the box's own down to one.
pub(crate) fn scaled(source: (i64, i64), (w, h): (i64, i64)) -> (i64, i64) {
    let rescale = |a: i64, b: i64, c: i64| (a * b + c) / (2 * c).max(1) * 2;
    let (fit_w, fit_h) = (rescale(h, source.0, source.1), rescale(w, source.1, source.0));
    (w.min(fit_w) & !1, h.min(fit_h) & !1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_sizes_are_ffmpegs() {
        // Measured with ffmpeg 7.1.
        assert_eq!(scaled((3840, 1636), (2560, 1091)), (2560, 1090));
        assert_eq!(scaled((3840, 1636), (426, 181)), (424, 180));
        assert_eq!(scaled((3840, 2160), (854, 480)), (854, 480));
        assert_eq!(scaled((1920, 804), (426, 178)), (426, 178));
    }

    #[test]
    fn resize_keeps_the_aspect_within_the_maximum() {
        assert_eq!(resize(1920, 1080, 1280, 0), (1280, 720));
        assert_eq!(resize(1920, 800, 0, 0), (1920, 800));
    }
}
