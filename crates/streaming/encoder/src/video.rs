//! Video stage: decode, filter chain, encode. The encoder stays open across bitrate changes; a size
//! change flushes it and the next frame opens a new one (`finish`, then `encode` rebuilds lazily).
use ffmpeg_next as ff;
use ff::codec::{context::Context, encoder, decoder};
use ff::filter;
use ff::format::Pixel;
use ff::{frame, Dictionary, Packet, Rational};

use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::Duration;

use crate::gpu::{self, Card, Hardware, Pool};
use crate::job::Encoder;

/// The packets and the frames kept between the decoder's thread and the encoder's: a 4K frame of 10 bits is 25 MB.
const PACKETS_AHEAD: usize = 16;
const FRAMES_AHEAD: usize = 6;
/// The card's frames kept out of its decoder: those waiting, the one filtered and those a filter or the encoder holds.
const FRAMES_HELD: i32 = FRAMES_AHEAD as i32 + 10;
/// The wait for a frame before the packet is offered again.
const RETRY: Duration = Duration::from_millis(2);

/// The encoder's time base: 90 kHz, as the MPEG-TS muxer's.
pub const ENC_TB: (i32, i32) = (1, 90_000);

pub struct Pipe {
    /// The decoder works on its own thread, while this one filters and encodes, as the ffmpeg command does.
    packets: Option<SyncSender<Packet>>,
    frames: Option<Receiver<frame::Video>>,
    /// What the decoder is opened with, at the first packet it is given: a copied video needs none.
    params: ff::codec::Parameters,
    hardware: Option<Hardware>,
    /// The encoder's header goes into the container's, not before each key frame.
    header: bool,
    /// Input video stream time base; frames and filter timestamps are in it.
    pub tb: Rational,
    fps: Rational,
    chain: String,
    cfg: Encoder,
    pub width: i64,
    pub height: i64,
    /// The graph and encoder; `None` until the next frame after a size change.
    graph: Option<filter::Graph>,
    enc: Option<encoder::Video>,
    /// Pixel format and size of the decoded frames, learnt from the first one.
    in_fmt: Option<(Pixel, u32, u32)>,
    /// The decoded frames' matrix: what the encoder takes when the filtered frames carry none.
    in_matrix: Option<ff::ffi::AVColorSpace>,
    /// The times of the frames coded as an IDR, not reached yet: a filter may hold frames back.
    keys: std::collections::VecDeque<f64>,
    /// The filter's own time base: a deinterlacer halves the source's.
    out_tb: Rational,
    /// The picture subtitle drawn on the filtered frames.
    pub pictures: Option<crate::pictures::Pictures>,
    card: Option<Card>,
    /// The card's frames for an encoder that takes no other, when the filters work in memory.
    pool: Option<Pool>,
    /// The times, in the encoder's time base, of the frames asked as an IDR and not coded yet.
    due: std::collections::VecDeque<i64>,
    /// The largest picture the stream may come to.
    pub opening: Option<(i64, i64)>,
    /// The parameter sets of an encoder at that size, once made.
    opened: Option<std::sync::Arc<[u8]>>,
}

/// Decodes the packets as they come, then what the decoder still holds; ends when the encoder's side is gone.
fn decode_all(mut dec: decoder::Video, packets: &Receiver<Packet>, frames: &SyncSender<frame::Video>) {
    let pass = |dec: &mut decoder::Video| loop {
        let mut frame = frame::Video::empty();
        if dec.receive_frame(&mut frame).is_err() {
            return true;
        }
        // A container that gives only decode times (AVI): the decoder tells the frame's own from them.
        if frame.pts().is_none() {
            let t = frame.timestamp();
            frame.set_pts(t);
        }
        if frames.send(frame).is_err() {
            return false;
        }
    };
    for packet in packets.iter() {
        if let Err(e) = dec.send_packet(&packet) {
            eprintln!("skipped packet: decode: {e}");
            continue;
        }
        if !pass(&mut dec) {
            return;
        }
    }
    if dec.send_eof().is_ok() {
        pass(&mut dec);
    }
}

impl Pipe {
    pub fn new(params: ff::codec::Parameters, tb: Rational, fps: Rational, chain: String, cfg: Encoder, width: i64, height: i64, hardware: Option<&Hardware>, header: bool) -> Self {
        Pipe { packets: None, frames: None, params, hardware: hardware.cloned(), header, tb, fps, chain, cfg, width, height, graph: None, enc: None, in_fmt: None, in_matrix: None, keys: Default::default(), out_tb: tb, pictures: None, card: None, pool: None, due: Default::default(), opening: None, opened: None }
    }

    /// Opens the card, when there is one, and the decoder.
    fn start(&mut self) -> Result<(), String> {
        if self.card.is_none() {
            self.card = self.hardware.as_ref().map(Card::open).transpose()?;
        }
        // Decoder threads chosen by the library, as the CLI's default; a single thread decodes 4K HEVC too slowly.
        let mut ctx = Context::from_parameters(self.params.clone()).map_err(|e| format!("decoder: {e}"))?;
        ctx.set_threading(ff::codec::threading::Config { kind: ff::codec::threading::Type::Frame, count: 0 });
        if let Some(card) = self.card.as_ref().filter(|card| card.frames) {
            card.decode(&mut ctx, FRAMES_HELD);
        }
        let mut dec = ctx.decoder().video().map_err(|e| format!("decoder: {e}"))?;
        // The frames no other is made from skip the loop filter: no error spreads, and the loss is not measurable once scaled.
        dec.skip_loop_filter(ff::codec::discard::Discard::NonReference);
        let (packets, taken) = sync_channel(PACKETS_AHEAD);
        let (made, frames) = sync_channel(FRAMES_AHEAD);
        std::thread::spawn(move || decode_all(dec, &taken, &made));
        (self.packets, self.frames) = (Some(packets), Some(frames));
        Ok(())
    }

    /// Hands one packet to the decoder and returns the frames ready by now; at the end (`None`), all that are left. A packet
    /// after the end opens another decoder: it is a key frame's.
    pub fn decode(&mut self, pkt: Option<Packet>) -> Result<Vec<frame::Video>, String> {
        let mut out = Vec::new();
        let Some(pkt) = pkt else {
            self.packets = None;
            out.extend(self.frames.take().iter().flat_map(|frames| frames.iter()));
            return Ok(out);
        };
        if self.packets.is_none() {
            self.start()?;
        }
        let Some(frames) = &self.frames else { return Ok(out) };
        let mut waiting = Some(pkt);
        while let (Some(pkt), Some(packets)) = (waiting.take(), &self.packets) {
            match packets.try_send(pkt) {
                Ok(()) => {}
                // The decoder is full: a frame is taken from it if it has one. It may have none, and need more packets to make
                // its first: neither side waits for the other without trying its own again.
                Err(TrySendError::Full(pkt)) => {
                    waiting = Some(pkt);
                    match frames.recv_timeout(RETRY) {
                        Ok(frame) => out.push(frame),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
        out.extend(frames.try_iter());
        Ok(out)
    }

    /// Filter and encode one decoded frame. `key`: the frame starts a segment, so it is coded as an IDR.
    pub fn encode(&mut self, f: &frame::Video, key: bool) -> Result<Vec<Packet>, String> {
        self.ensure_open(f)?;
        let g = self.graph.as_mut().unwrap();
        g.get("in").unwrap().source().add(f).map_err(|e| format!("filter in: {e}"))?;
        if let (true, Some(pts)) = (key, f.pts()) {
            self.keys.push_back(pts as f64 * f64::from(self.tb));
        }
        self.drain_graph()
    }

    /// End of the current encoder: flush the graph and the encoder, and close both, so a new size can open.
    pub fn finish(&mut self) -> Result<Vec<Packet>, String> {
        let Some(g) = self.graph.as_mut() else { return Ok(Vec::new()) };
        g.get("in").unwrap().source().flush().map_err(|e| format!("filter flush: {e}"))?;
        let mut pkts = self.drain_graph()?;
        if let Some(enc) = self.enc.as_mut() {
            enc.send_eof().map_err(|e| format!("encoder eof: {e}"))?;
            pkts.extend(receive_all(enc, self.fps, &mut self.due)?);
        }
        self.graph = None;
        self.enc = None;
        self.pool = None;
        Ok(pkts)
    }

    /// The next graph is built with this chain.
    pub fn set_chain(&mut self, chain: String) {
        self.chain = chain;
    }

    /// The next encoder opens at this size.
    pub fn resize(&mut self, width: i64, height: i64) {
        self.width = width;
        self.height = height;
    }

    /// New bitrate and VBV size for the encoder that is open, applied before the next frame it codes.
    pub fn set_rate(&mut self, maxrate: i64, bufsize: i64) {
        self.cfg.maxrate = maxrate;
        self.cfg.bufsize = bufsize;
        if let Some(enc) = self.enc.as_mut() {
            let crf = self.cfg.crf.is_some();
            // SAFETY: the context is the open encoder's own, used only from this thread.
            unsafe {
                let c = enc.as_mut_ptr();
                if !crf {
                    (*c).bit_rate = maxrate;
                }
                (*c).rc_max_rate = self.cfg.ceiling();
                (*c).rc_buffer_size = bufsize as _;
            }
        }
    }

    fn drain_graph(&mut self) -> Result<Vec<Packet>, String> {
        let mut pkts = Vec::new();
        let g = self.graph.as_mut().unwrap();
        loop {
            let mut out = frame::Video::empty();
            if g.get("out").unwrap().sink().frame(&mut out).is_err() {
                break;
            }
            // The encoder opens on the first filtered frame, which carries the picture properties to code.
            if self.enc.is_none() {
                let (enc, pool) = open_encoder(&self.cfg, self.width, self.height, self.fps, &out, self.in_matrix, self.card.as_ref(), self.header)?;
                self.pool = pool;
                // SAFETY: plain field of the open encoder's context.
                let reorder = unsafe { (*enc.as_ptr()).has_b_frames } as f64;
                let expected = if self.cfg.software() { crate::REORDER_FRAMES } else { 0.0 };
                if reorder != expected {
                    return Err(format!("encoder holds {reorder} frames of reorder delay, not {expected}"));
                }
                self.enc = Some(enc);
                if let (Some((w, h)), None) = (self.opening, &self.opened) {
                    self.opened = Some(parameter_sets(&self.cfg, w & !1, h & !1, self.fps, &out, self.in_matrix)?);
                }
            }
            let enc = self.enc.as_mut().unwrap();
            // As the ffmpeg command: the picture type is the encoder's choice, except at a segment start (an IDR).
            let t = out.pts().map(|pts| pts as f64 * f64::from(self.out_tb));
            if self.keys.front().is_some_and(|&key| t.is_none_or(|t| t >= key - 1e-4)) {
                out.set_kind(ff::util::picture::Type::I);
                self.keys.pop_front();
                self.due.extend(t.map(|t| (t * f64::from(ENC_TB.1)).round() as i64));
            } else {
                out.set_kind(ff::util::picture::Type::None);
            }
            if out.width() as i64 != self.width || out.height() as i64 != self.height {
                return Err(format!("frame {}x{} for an encoder of {}x{}", out.width(), out.height(), self.width, self.height));
            }
            if let (Some(pictures), Some(t)) = (self.pictures.as_mut(), t) {
                pictures.draw(&mut out, t)?;
            }
            out.set_pts(t.map(|t| (t * f64::from(ENC_TB.1)).round() as i64));
            // The cards take the two chroma planes as one, and some only what is in their own memory.
            if !self.cfg.software() && !gpu::on_card(&out) && out.format() == Pixel::YUV420P {
                out = gpu::nv12(&out);
            }
            if let Some(pool) = &self.pool {
                out = pool.upload(&out)?;
            }
            enc.send_frame(&out).map_err(|e| format!("encode: {e}"))?;
            pkts.extend(receive_all(enc, self.fps, &mut self.due)?);
        }
        Ok(pkts)
    }

    /// Opens the graph and encoder at the current size, from the first frame's format.
    fn ensure_open(&mut self, f: &frame::Video) -> Result<(), String> {
        if self.graph.is_some() {
            return Ok(());
        }
        let (pix, w, h) = (f.format(), f.width(), f.height());
        self.in_fmt.get_or_insert((pix, w, h));
        // SAFETY: the frame is the decoder's output, read only.
        self.in_matrix.get_or_insert(unsafe { (*f.as_ptr()).colorspace });
        // The source's sample aspect ratio goes into the graph: scale derives the output's from it, as the ffmpeg command does.
        let sar = f.aspect_ratio();
        let (sn, sd) = if sar.numerator() > 0 && sar.denominator() > 0 { (sar.numerator(), sar.denominator()) } else { (1, 1) };
        let args = format!(
            "video_size={}x{}:pix_fmt={}:time_base={}/{}:pixel_aspect={}/{}",
            w,
            h,
            pix as i32,
            self.tb.numerator(),
            self.tb.denominator(),
            sn,
            sd
        );
        let mut chain = self.chain.replace("{w}", &self.width.to_string()).replace("{h}", &self.height.to_string());
        let card = self.card.as_ref();
        // The card does not decode this stream: its frames are made in memory, and sent to the filters.
        if card.is_some_and(|card| card.frames) && !gpu::on_card(f) {
            chain = format!("format={},hwupload,{chain}", if gpu::depth(pix) > 8 { "p010" } else { "nv12" });
        }
        let mut g = filter::Graph::new();
        let buffer = filter::find("buffer").ok_or("no buffer filter")?;
        let sink = filter::find("buffersink").ok_or("no buffersink filter")?;
        add_source(&mut g, &buffer, &args, f)?;
        g.add(&sink, "out", "").map_err(|e| format!("buffersink: {e}"))?;
        g.output("in", 0).and_then(|p| p.input("out", 0)).and_then(|p| p.parse(&chain)).map_err(|e| format!("filter chain: {e}"))?;
        if let Some(card) = card {
            card.filters(&mut g);
        }
        g.validate().map_err(|e| format!("filter validate: {e}"))?;
        // The encoder takes the size the chain outputs: a 2.39:1 film scaled into a 16:9 box is shorter than the box.
        let (ow, oh) = {
            let mut sink = g.get("out").ok_or("no sink")?;
            // SAFETY: as below.
            self.out_tb = Rational::from(unsafe { ff::ffi::av_buffersink_get_time_base(sink.as_mut_ptr()) });
            // SAFETY: the sink context belongs to the graph we just validated.
            unsafe { (ff::ffi::av_buffersink_get_w(sink.as_mut_ptr()) as i64, ff::ffi::av_buffersink_get_h(sink.as_mut_ptr()) as i64) }
        };
        self.width = ow;
        self.height = oh;
        self.graph = Some(g);
        Ok(())
    }

    pub fn encoder(&self) -> Option<&encoder::Video> {
        self.enc.as_ref()
    }

    /// The parameter sets a segment starts with before its own, while the picture is smaller than the stream may come to. A
    /// player opens its decoder at the first ones it reads (ExoPlayer's `H264Reader`), whatever the playlist announces, and
    /// Amlogic's decoder takes no 4K once opened at 1080p or less; opened in 4K it follows every size. The segment's own sets
    /// have the same ids and come before any picture: they are the ones it is decoded with.
    pub fn opening_header(&self) -> Option<std::sync::Arc<[u8]>> {
        let (w, h) = self.opening?;
        self.opened.clone().filter(|_| self.width * self.height < w * h)
    }
}

/// Opens libx264 at `width` x `height`. Like the ffmpeg command, the picture properties (colour range, primaries, transfer,
/// matrix, chroma location, sample aspect ratio, field order) are taken from the first filtered frame before the open.
/// The GOP is 250 frames, the command's default, with an IDR at every segment start.
/// Opens an encoder with the job's settings on a blank frame, before anything is reported, and refuses a job whose
/// encoder does not hold `REORDER_FRAMES` of reorder delay (the audio cuts depend on it).
pub fn check_reorder(cfg: &Encoder, width: i64, height: i64, fps: Rational) -> Result<(), String> {
    let blank = frame::Video::new(Pixel::YUV420P, width as u32, height as u32);
    let (enc, _) = open_encoder(cfg, width, height, fps, &blank, None, None, false)?;
    // SAFETY: plain field of the open encoder's context.
    let reorder = unsafe { (*enc.as_ptr()).has_b_frames } as f64;
    if reorder != crate::REORDER_FRAMES {
        return Err(format!("encoder holds {reorder} frames of reorder delay; the audio cuts assume {}", crate::REORDER_FRAMES));
    }
    Ok(())
}

/// The SPS and PPS of the stream's encoder at another size, with `first`'s colours and shape.
fn parameter_sets(cfg: &Encoder, width: i64, height: i64, fps: Rational, first: &frame::Video, in_matrix: Option<ff::ffi::AVColorSpace>) -> Result<std::sync::Arc<[u8]>, String> {
    // A card's encoder would want its frames: only the header is made, and x264's says the same.
    let mut cfg = cfg.clone();
    if !cfg.software() {
        (cfg.encoder, cfg.preset, cfg.crf, cfg.x264opts) = (None, "veryfast".into(), Some(23.0), String::new());
    }
    // The picture keeps its shape at every size, so its pixels do not: a 426x240 one's 640:639 is 1:1 in 3840x2160.
    let mut like = first.clone();
    // SAFETY: plain fields of our own copy of the frame.
    unsafe {
        let sar = &mut (*like.as_mut_ptr()).sample_aspect_ratio;
        if sar.num > 0 && sar.den > 0 {
            let (num, den) = (sar.num as i64 * first.width() as i64 * height, sar.den as i64 * first.height() as i64 * width);
            ff::ffi::av_reduce(&mut sar.num, &mut sar.den, num, den, u16::MAX as i64);
        }
    }
    let (enc, _) = open_encoder(&cfg, width, height, fps, &like, in_matrix, None, true)?;
    // SAFETY: the open encoder's own buffer, copied while it lives.
    let sets = unsafe {
        let c = enc.as_ptr();
        if (*c).extradata.is_null() { &[][..] } else { std::slice::from_raw_parts((*c).extradata, (*c).extradata_size as usize) }
    };
    if sets.is_empty() { Err("the encoder gave no parameter sets".into()) } else { Ok(sets.into()) }
}

fn open_encoder(cfg: &Encoder, width: i64, height: i64, fps: Rational, first: &frame::Video, in_matrix: Option<ff::ffi::AVColorSpace>, card: Option<&Card>, header: bool) -> Result<(encoder::Video, Option<Pool>), String> {
    let codec = encoder::find_by_name(cfg.name()).ok_or(format!("no encoder {}", cfg.name()))?;
    let mut ctx = Context::new_with_codec(codec).encoder().video().map_err(|e| format!("encoder: {e}"))?;
    ctx.set_width(width as u32);
    ctx.set_height(height as u32);
    ctx.set_format(if cfg.software() { Pixel::YUV420P } else { Pixel::NV12 });
    ctx.set_time_base(ENC_TB);
    ctx.set_frame_rate(Some(fps));
    ctx.set_gop(250);
    // The VBV cap is rc_max_rate with rc_buffer_size, as the command's -maxrate and -bufsize. A bit rate is set only in ABR
    // mode: with a crf the command sets none, and x264 then runs CRF with the cap.
    if cfg.crf.is_none() {
        ctx.set_bit_rate(cfg.maxrate as usize);
    }
    // SAFETY: the context is not open yet; the frame is the filter's output, read only.
    unsafe {
        let c = ctx.as_mut_ptr();
        let p = first.as_ptr();
        (*c).rc_max_rate = cfg.ceiling();
        (*c).rc_buffer_size = cfg.bufsize as _;
        (*c).color_range = (*p).color_range;
        (*c).color_primaries = (*p).color_primaries;
        (*c).color_trc = (*p).color_trc;
        // A matrix the filter leaves untagged is the decoder's; an untagged source stays untagged, as the CLI writes it.
        let unset = ff::ffi::AVColorSpace::AVCOL_SPC_UNSPECIFIED;
        (*c).colorspace = match ((*p).colorspace, in_matrix) {
            (m, _) if m != unset => m,
            (_, Some(m)) => m,
            _ => (*p).colorspace,
        };
        (*c).chroma_sample_location = (*p).chroma_location;
        (*c).sample_aspect_ratio = (*p).sample_aspect_ratio;
        (*c).bits_per_raw_sample = 8;
        if header {
            (*c).flags |= ff::ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
        }
        (*c).field_order = if (*p).interlaced_frame != 0 {
            if (*p).top_field_first != 0 { ff::ffi::AVFieldOrder::AV_FIELD_TT } else { ff::ffi::AVFieldOrder::AV_FIELD_BB }
        } else {
            ff::ffi::AVFieldOrder::AV_FIELD_PROGRESSIVE
        };
    }
    let mut opts = Dictionary::new();
    if !cfg.software() {
        // No frame ahead of its turn: `receive_all` gives the delay the audio cuts count on.
        ctx.set_max_b_frames(0);
        let pool = match card {
            // SAFETY: the context is not open yet.
            Some(card) => card.encoder(unsafe { ctx.as_mut_ptr() }, first, cfg.name() == "h264_vaapi")?,
            None => None,
        };
        cfg.options.iter().for_each(|(name, value)| opts.set(name, value));
        return ctx.open_as_with(codec, opts).map(|enc| (enc, pool)).map_err(|e| format!("open {}: {e}", cfg.name()));
    }
    opts.set("preset", &cfg.preset);
    if let Some(crf) = cfg.crf {
        opts.set("crf", &crf.to_string());
    }
    // Refused when empty.
    if !cfg.x264opts.is_empty() {
        opts.set("x264opts", &cfg.x264opts);
    }
    opts.set("sc_threshold", "0");
    // 16 frame threads: with the host's 44 the first packet waits for ~44 frames (measured: first segment 0.5-1 s later).
    opts.set("threads", "16");
    ctx.open_as_with(codec, opts).map(|enc| (enc, None)).map_err(|e| format!("open libx264: {e}"))
}

/// The packets made by now, each decoded as long before it shows as x264's: the audio cuts count on `REORDER_FRAMES`, and an
/// encoder that keeps the frames in their order has none. A segment that does not start on an IDR is an error (`due`).
fn receive_all(enc: &mut encoder::Video, fps: Rational, due: &mut std::collections::VecDeque<i64>) -> Result<Vec<Packet>, String> {
    // SAFETY: plain field of the open encoder's context.
    let missing = crate::REORDER_FRAMES - unsafe { (*enc.as_ptr()).has_b_frames } as f64;
    let early = (missing / f64::from(fps) * f64::from(ENC_TB.1)).round() as i64;
    let mut out = Vec::new();
    loop {
        let mut p = Packet::empty();
        if enc.receive_packet(&mut p).is_err() {
            break;
        }
        if early > 0 {
            p.set_dts(p.pts().map(|pts| pts - early));
        }
        if due.front().is_some_and(|&key| p.pts() == Some(key)) {
            due.pop_front();
            if !p.is_key() {
                return Err("the encoder ignored the key frame a segment starts with".into());
            }
        }
        out.push(p);
    }
    Ok(out)
}

/// The graph's input, described by `first`; frames on a card also bring their pool, which only the parameters carry.
fn add_source(g: &mut filter::Graph, buffer: &filter::Filter, args: &str, first: &frame::Video) -> Result<(), String> {
    if !gpu::on_card(first) {
        return g.add(buffer, "in", args).map(drop).map_err(|e| format!("buffer: {e}"));
    }
    let failed = |code: i32| format!("buffer: {}", ff::Error::from(code));
    let settings = std::ffi::CString::new(args).map_err(|_| "buffer: bad description")?;
    // SAFETY: the filter is allocated in our graph, given its parameters, then started; the parameters are copied by the call.
    unsafe {
        let context = ff::ffi::avfilter_graph_alloc_filter(g.as_mut_ptr(), buffer.as_ptr(), c"in".as_ptr());
        let parameters = ff::ffi::av_buffersrc_parameters_alloc();
        if context.is_null() || parameters.is_null() {
            return Err("buffer: out of memory".into());
        }
        (*parameters).hw_frames_ctx = (*first.as_ptr()).hw_frames_ctx;
        let code = ff::ffi::av_buffersrc_parameters_set(context, parameters);
        ff::ffi::av_free(parameters as *mut std::ffi::c_void);
        if code < 0 {
            return Err(failed(code));
        }
        let code = ff::ffi::avfilter_init_str(context, settings.as_ptr());
        if code < 0 {
            return Err(failed(code));
        }
    }
    Ok(())
}

impl Pipe {
    /// Constant rate factor for the next encoder to open.
    pub fn set_crf(&mut self, crf: f64) {
        self.cfg.crf = Some(crf);
    }

    /// Current (maxrate, bufsize).
    pub fn rate(&self) -> (i64, i64) {
        (self.cfg.maxrate, self.cfg.bufsize)
    }
}
