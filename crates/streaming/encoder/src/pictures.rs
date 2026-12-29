//! Picture subtitles (PGS, DVD): the track's own packets, read with the film's, decoded and laid on the encoded picture. The
//! canvas they are placed on is stretched over the picture, as Jellyfin's overlay does.
use ffmpeg_next as ff;
use ff::ffi;
use ff::{frame, Packet};
use std::collections::VecDeque;

/// One bitmap of a title, in straight RGBA, at its place on the canvas.
struct Bitmap {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    rgba: Vec<[u8; 4]>,
}

/// What is shown from `start` on, until `end` or the next title: no bitmap clears the screen.
struct Title {
    start: f64,
    end: f64,
    bitmaps: Vec<Bitmap>,
    /// The planes made of it for the picture size `.0`, once it was drawn.
    drawn: Option<((usize, usize), Vec<Layer>)>,
}

/// A bitmap scaled to the picture: from an even corner, with even sides, so that its chroma falls on the picture's.
struct Layer {
    x: usize,
    y: usize,
    w: usize,
    luma: Vec<(u8, u8)>,
    chroma: Vec<(u8, u8, u8)>,
}

pub struct Pictures {
    ctx: *mut ffi::AVCodecContext,
    /// The canvas when the track does not name one: the film's own size.
    source: (i32, i32),
    titles: VecDeque<Title>,
}

impl Pictures {
    pub fn new(params: &ff::codec::Parameters, source: (i32, i32)) -> Result<Self, String> {
        // SAFETY: a decoder context this struct owns: allocated here, freed when it is dropped; the parameters are only read.
        unsafe {
            let p = params.as_ptr();
            let codec = ffi::avcodec_find_decoder((*p).codec_id);
            if codec.is_null() || (*p).codec_type != ffi::AVMediaType::AVMEDIA_TYPE_SUBTITLE {
                return Err("subtitles: no decoder for the track".into());
            }
            let ctx = ffi::avcodec_alloc_context3(codec);
            if ctx.is_null() {
                return Err("subtitles: no memory".into());
            }
            let pictures = Pictures { ctx, source, titles: VecDeque::new() };
            if ffi::avcodec_parameters_to_context(ctx, p) < 0 || ffi::avcodec_open2(ctx, codec, std::ptr::null_mut()) < 0 {
                return Err("subtitles: the decoder does not open".into());
            }
            Ok(pictures)
        }
    }

    /// Decodes one packet of the track, shown from `t` seconds of the film. A corrupt one is skipped.
    pub fn packet(&mut self, pkt: &Packet, t: f64) {
        use ff::packet::Ref;
        // SAFETY: the subtitle is zeroed before the call and freed after; its bitmaps are read within the sizes it gives.
        unsafe {
            let mut sub: ffi::AVSubtitle = std::mem::zeroed();
            let mut got = 0;
            if ffi::avcodec_decode_subtitle2(self.ctx, &mut sub, &mut got, pkt.as_ptr() as *mut _) < 0 {
                eprintln!("larafin-encoder: subtitle at {t:.3} s skipped: it does not decode");
                return;
            }
            if got == 0 {
                return;
            }
            let mut bitmaps = Vec::new();
            for i in 0..sub.num_rects as usize {
                let r = &**sub.rects.add(i);
                if r.type_ != ffi::AVSubtitleType::SUBTITLE_BITMAP || r.data[0].is_null() || r.data[1].is_null() || r.w <= 0 || r.h <= 0 || r.x < 0 || r.y < 0 {
                    continue;
                }
                let (w, h) = (r.w as usize, r.h as usize);
                let palette = std::slice::from_raw_parts(r.data[1] as *const u32, 256);
                let mut rgba = Vec::with_capacity(w * h);
                for y in 0..h {
                    let line = std::slice::from_raw_parts(r.data[0].add(y * r.linesize[0] as usize), w);
                    rgba.extend(line.iter().map(|&c| {
                        let [a, red, green, blue] = palette[c as usize].to_be_bytes();
                        [red, green, blue, a]
                    }));
                }
                bitmaps.push(Bitmap { x: r.x as usize, y: r.y as usize, w, h, rgba });
            }
            let start = t + f64::from(sub.start_display_time) / 1000.0;
            // PGS names no end: the next title, or an empty one, ends it.
            let end = if sub.end_display_time == u32::MAX || sub.end_display_time <= sub.start_display_time { f64::INFINITY } else { t + f64::from(sub.end_display_time) / 1000.0 };
            ffi::avsubtitle_free(&mut sub);
            self.titles.push_back(Title { start, end, bitmaps, drawn: None });
        }
    }

    /// Lays the title of `t` seconds on `out`, a frame in 8-bit 4:2:0.
    pub fn draw(&mut self, out: &mut frame::Video, t: f64) -> Result<(), String> {
        while self.titles.get(1).is_some_and(|next| next.start <= t + 1e-3) {
            self.titles.pop_front();
        }
        // SAFETY: plain fields of the open context.
        let canvas = unsafe { ((*self.ctx).width, (*self.ctx).height) };
        let canvas = if canvas.0 > 0 && canvas.1 > 0 { canvas } else { self.source };
        let Some(title) = self.titles.front_mut().filter(|s| s.start <= t + 1e-3 && t < s.end && !s.bitmaps.is_empty()) else { return Ok(()) };
        let size = (out.width() as usize, out.height() as usize);
        if title.drawn.as_ref().is_none_or(|(s, _)| *s != size) {
            let scale = (size.0 as f64 / f64::from(canvas.0), size.1 as f64 / f64::from(canvas.1));
            title.drawn = Some((size, title.bitmaps.iter().filter_map(|b| layer(b, scale, size)).collect()));
        }
        // SAFETY: the frame is ours; a buffer it shares with the filter is copied first.
        if unsafe { ffi::av_frame_make_writable(out.as_mut_ptr()) } < 0 {
            return Err("subtitles: the frame cannot be written".into());
        }
        let mix = |under: u8, over: u8, a: u8| ((u32::from(under) * (255 - u32::from(a)) + u32::from(over) * u32::from(a) + 127) / 255) as u8;
        for l in &title.drawn.as_ref().unwrap().1 {
            let stride = out.stride(0);
            let plane = out.data_mut(0);
            for (row, line) in l.luma.chunks_exact(l.w).enumerate() {
                let at = (l.y + row) * stride + l.x;
                for (px, &(y, a)) in plane[at..at + l.w].iter_mut().zip(line).filter(|(_, v)| v.1 > 0) {
                    *px = mix(*px, y, a);
                }
            }
            for p in 1..3 {
                let stride = out.stride(p);
                let plane = out.data_mut(p);
                for (row, line) in l.chroma.chunks_exact(l.w / 2).enumerate() {
                    let at = (l.y / 2 + row) * stride + l.x / 2;
                    for (px, &(u, v, a)) in plane[at..at + l.w / 2].iter_mut().zip(line).filter(|(_, c)| c.2 > 0) {
                        *px = mix(*px, if p == 1 { u } else { v }, a);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        // SAFETY: allocated in `new`, freed once.
        unsafe { ffi::avcodec_free_context(&mut self.ctx) }
    }
}

/// `b` scaled by `scale` for a picture of `size`; None when it lies outside.
fn layer(b: &Bitmap, scale: (f64, f64), size: (usize, usize)) -> Option<Layer> {
    // The picture's sides are even: the last column and row are too.
    let span = |at: usize, len: usize, scale: f64, max: usize| {
        let from = (at as f64 * scale).floor() as usize & !1;
        let to = (((at + len) as f64 * scale).ceil() as usize + 1 & !1).min(max & !1);
        (from, to.saturating_sub(from))
    };
    let ((x, w), (y, h)) = (span(b.x, b.w, scale.0, size.0), span(b.y, b.h, scale.1, size.1));
    if w == 0 || h == 0 {
        return None;
    }
    // Each side apart: for a pixel of the picture, the pixels of the bitmap under it and their shares.
    let weights = |from: usize, len: usize, at: usize, src: usize, scale: f64| -> Vec<Vec<(usize, f32)>> {
        let width = (1.0 / scale).max(1.0);
        (from..from + len)
            .map(|d| {
                let center = (d as f64 + 0.5) / scale - at as f64;
                let (lo, hi) = (center - width, center + width);
                let shares: Vec<(i64, f64)> = (lo.floor() as i64..=hi.ceil() as i64).map(|s| (s, 1.0 - ((s as f64 + 0.5 - center) / width).abs())).filter(|s| s.1 > 0.0).collect();
                let sum: f64 = shares.iter().map(|s| s.1).sum();
                shares.into_iter().filter(|&(s, _)| s >= 0 && (s as usize) < src).map(|(s, v)| (s as usize, (v / sum) as f32)).collect()
            })
            .collect()
    };
    let (columns, rows) = (weights(x, w, b.x, b.w, scale.0), weights(y, h, b.y, b.h, scale.1));
    // Colours weighed by their opacity: a transparent pixel's colour does not bleed into the edge.
    let mut wide = vec![[0f32; 4]; w * b.h];
    for (line, out) in b.rgba.chunks_exact(b.w).zip(wide.chunks_exact_mut(w)) {
        for (px, shares) in out.iter_mut().zip(&columns) {
            for &(s, v) in shares {
                let c = line[s];
                let a = f32::from(c[3]) * v;
                (0..3).for_each(|i| px[i] += f32::from(c[i]) * a);
                px[3] += a;
            }
        }
    }
    let mut full = vec![[0f32; 4]; w * h];
    for (out, shares) in full.chunks_exact_mut(w).zip(&rows) {
        for &(s, v) in shares {
            for (px, c) in out.iter_mut().zip(&wide[s * w..(s + 1) * w]) {
                (0..4).for_each(|i| px[i] += c[i] * v);
            }
        }
    }
    // BT.709, limited range: the encoded picture's own.
    let rgb = |c: &[f32; 4]| if c[3] > 0.0 { [c[0] / c[3], c[1] / c[3], c[2] / c[3]] } else { [0.0; 3] };
    let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    let luma = full.iter().map(|c| {
        let [r, g, b] = rgb(c);
        (byte(16.0 + (0.2126 * r + 0.7152 * g + 0.0722 * b) * 219.0 / 255.0), byte(c[3]))
    });
    let luma = luma.collect();
    let mut chroma = Vec::with_capacity(w * h / 4);
    for row in (0..h).step_by(2) {
        for col in (0..w).step_by(2) {
            let mut c = [0f32; 4];
            for at in [row * w + col, row * w + col + 1, (row + 1) * w + col, (row + 1) * w + col + 1] {
                (0..4).for_each(|i| c[i] += full[at][i] / 4.0);
            }
            let [r, g, b] = rgb(&c);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            chroma.push((byte(128.0 + (b - y) / 1.8556 * 224.0 / 255.0), byte(128.0 + (r - y) / 1.5748 * 224.0 / 255.0), byte(c[3])));
        }
    }
    Some(Layer { x, y, w, luma, chroma })
}
