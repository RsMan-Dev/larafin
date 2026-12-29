use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use resvg::{tiny_skia, usvg};

use crate::effects::{Effects, paint};

/// The longest side an SVG is drawn at.
const SVG_SIDE: u32 = 2000;

/// The size that fits the box, keeping the ratio and never enlarging.
fn fit((w0, h0): (u64, u64), (bw, bh): (Option<u32>, Option<u32>)) -> (u32, u32) {
    let limit = |b: Option<u32>| b.map_or(f64::INFINITY, f64::from);
    let scale = (limit(bw) / w0 as f64).min(limit(bh) / h0 as f64).min(1.0);
    ((w0 as f64 * scale).round().max(1.0) as u32, (h0 as f64 * scale).round().max(1.0) as u32)
}

/// Decodes and shrinks on a blocking thread, then paints the effects; a transparent image (a logo) stays PNG, the rest goes out as JPEG.
pub(crate) fn encode(bytes: &[u8], svg: bool, size: Option<(u64, u64)>, bounds: (Option<u32>, Option<u32>), quality: u8, fx: &Effects) -> laravel::Result<(Vec<u8>, &'static str)> {
    let picture = if svg {
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &usvg::Resolvers::default())?;
        let intrinsic = size.unwrap_or_else(|| (tree.size().width().ceil() as u64, tree.size().height().ceil() as u64));
        let (w, h) = fit(intrinsic, bounds);
        // An SVG is drawn at most SVG_SIDE px a side, as Jellyfin's SkiaEncoder does.
        let (w, h) = fit((w.into(), h.into()), (Some(SVG_SIDE), Some(SVG_SIDE)));
        DynamicImage::ImageRgba8(rasterize(&tree, w, h))
    } else {
        let (w, h) = fit(size.expect("a raster picture has a stored size"), bounds);
        image::load_from_memory(bytes)?.resize_exact(w, h, FilterType::Triangle)
    };
    let (w, h) = (picture.width(), picture.height());
    let alpha = picture.color().has_alpha() || fx.background.is_some_and(|c| c[3] < 255);
    let img = if *fx == Effects::default() { picture } else { DynamicImage::ImageRgba8(paint(&picture, fx)) };
    let ext = fx.format.unwrap_or(if alpha { "png" } else { "jpg" });
    let mut out = Vec::new();
    match ext {
        "png" => img.into_rgba8().write_with_encoder(PngEncoder::new(&mut out))?,
        // shortcut: the WebP encoder is lossless, so the quality setting does not apply to it.
        "webp" => img.into_rgba8().write_with_encoder(WebPEncoder::new_lossless(&mut out))?,
        _ => {
            // Baseline 4:2:0 with optimised tables decodes fastest in Chromium: a third faster than 4:4:4, twice as fast as progressive or WebP.
            let mut encoder = Encoder::new(&mut out, quality);
            encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
            encoder.set_optimized_huffman_tables(true);
            encoder.encode(img.into_rgb8().as_raw(), u16::try_from(w)?, u16::try_from(h)?, ColorType::Rgb)?;
        }
    }
    Ok((out, ext))
}

/// The SVG drawn at `w` by `h` pixels, transparent where it is, with no text and no system fonts.
fn rasterize(tree: &usvg::Tree, w: u32, h: u32) -> RgbaImage {
    let size = tree.size();
    let mut pixmap = tiny_skia::Pixmap::new(w, h).expect("an SVG is drawn at most SVG_SIDE px a side");
    let scale = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(tree, scale, &mut pixmap.as_mut());
    RgbaImage::from_raw(w, h, pixmap.take_demultiplied()).expect("the pixmap holds w by h pixels")
}
