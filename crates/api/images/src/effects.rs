use image::imageops;
use image::{DynamicImage, Rgba, RgbaImage};
use sha2::{Digest, Sha256};

use crate::query::ImageQuery;

/// Jellyfin's processing options: the format, the blur, the background, the shade, and the played and unplayed badges.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Effects {
    pub(crate) format: Option<&'static str>,
    pub(crate) blur: u32,
    pub(crate) background: Option<[u8; 4]>,
    pub(crate) shade: Option<f64>,
    pub(crate) percent: f64,
    pub(crate) unplayed: Option<u32>,
}

impl Effects {
    pub(crate) fn of(query: &ImageQuery) -> Self {
        Self {
            format: match query.format.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("png") => Some("png"),
                Some("webp") => Some("webp"),
                Some("jpg" | "jpeg") => Some("jpg"),
                _ => None,
            },
            blur: query.blur.unwrap_or(0),
            background: given(&query.background_color).and_then(hex),
            shade: given(&query.foreground_layer).map(|layer| layer.parse().unwrap_or(0.4)),
            percent: query.percent_played.unwrap_or(0.0),
            unplayed: query.unplayed_count,
        }
    }

    /// Names the cache file of these effects, empty for a plain resize so that its name stays.
    pub(crate) fn key(&self) -> String {
        if *self == Self::default() {
            return String::new();
        }
        hex::encode(&Sha256::digest(format!("{self:?}"))[..8])
    }
}

fn given(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// `#rrggbb` or `#aarrggbb`, as Skia reads a colour; another spelling is ignored.
// shortcut: colour names are not read, only the hexadecimal forms, as jellyfin-web sends them.
fn hex(text: &str) -> Option<[u8; 4]> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some([(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]),
        8 => Some([(value >> 16) as u8, (value >> 8) as u8, value as u8, (value >> 24) as u8]),
        _ => None,
    }
}

/// Jellyfin's overlay: the picture on its background, blurred, shaded, then the unplayed badge and the played bar.
pub(crate) fn paint(picture: &DynamicImage, fx: &Effects) -> RgbaImage {
    let (w, h) = (picture.width(), picture.height());
    let mut canvas = RgbaImage::from_pixel(w, h, Rgba(fx.background.unwrap_or([0; 4])));
    let mut layer = picture.to_rgba8();
    if fx.blur > 0 {
        layer = imageops::blur(&layer, fx.blur as f32);
    }
    imageops::overlay(&mut canvas, &layer, 0, 0);
    if let Some(opacity) = fx.shade {
        for pixel in canvas.pixels_mut() {
            for channel in &mut pixel.0[..3] {
                *channel = (f64::from(*channel) * opacity.clamp(0.0, 1.0)) as u8;
            }
        }
    }
    if let Some(count) = fx.unplayed {
        badge(&mut canvas, count);
    }
    if fx.percent > 0.0 {
        played_bar(&mut canvas, fx.percent);
    }
    canvas
}

/// The bottom 8 rows: a dark track, and the played part in blue, as Jellyfin's `PercentPlayedDrawer`.
fn played_bar(canvas: &mut RgbaImage, percent: f64) {
    let (w, h) = canvas.dimensions();
    let filled = (f64::from(w.saturating_sub(1)) * percent / 100.0) as u32;
    for y in h.saturating_sub(8)..h {
        for x in 0..w {
            let src = if x < filled { [0, 0xa4, 0xdc, 0xff] } else { [0, 0, 0, 0x99] };
            over(canvas.get_pixel_mut(x, y), src);
        }
    }
}

/// A blue disc of radius 20 at 38 pixels from the top right corner, the count in white over it.
// shortcut: the digits come from a 3x5 bitmap font scaled by 3, as no font is shipped; counts over 3 digits overflow the disc.
fn badge(canvas: &mut RgbaImage, count: u32) {
    let (cx, cy) = (i64::from(canvas.width()) - 38, 38);
    for dy in -20i64..=20 {
        for dx in -20i64..=20 {
            if dx * dx + dy * dy <= 400 {
                put(canvas, cx + dx, cy + dy, [0, 0xa4, 0xdc, 0xcc]);
            }
        }
    }
    let text = count.to_string();
    let left = cx - (text.len() as i64 * 12 - 3) / 2;
    for (i, digit) in text.bytes().enumerate() {
        for (row, bits) in DIGITS[usize::from(digit - b'0')].iter().enumerate() {
            for col in 0..3u8 {
                if bits >> (2 - col) & 1 == 1 {
                    for sy in 0..3 {
                        for sx in 0..3 {
                            put(canvas, left + i as i64 * 12 + i64::from(col) * 3 + sx, cy - 7 + row as i64 * 3 + sy, [255; 4]);
                        }
                    }
                }
            }
        }
    }
}

/// The digits 0 to 9, one row per entry, the 3 low bits of each row being the pixels from left to right.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Sets a pixel if it is on the canvas.
fn put(canvas: &mut RgbaImage, x: i64, y: i64, src: [u8; 4]) {
    if let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y))
        && x < canvas.width()
        && y < canvas.height()
    {
        over(canvas.get_pixel_mut(x, y), src);
    }
}

/// Source-over blending of one colour onto a pixel.
fn over(dst: &mut Rgba<u8>, src: [u8; 4]) {
    let a = f32::from(src[3]) / 255.0;
    for c in 0..3 {
        dst.0[c] = (f32::from(src[c]) * a + f32::from(dst.0[c]) * (1.0 - a)).round() as u8;
    }
    dst.0[3] = (f32::from(src[3]) + f32::from(dst.0[3]) * (1.0 - a)).round() as u8;
}
