//! Video stage: decode, filter chain, encode. The encoder stays open across bitrate changes; a size
//! change flushes it and the next frame opens a new one (`finish`, then `encode` rebuilds lazily).
use ffmpeg_next as ff;
use ff::codec::{context::Context, encoder, decoder};
use ff::filter;
use ff::format::Pixel;
use ff::{frame, Dictionary, Packet, Rational};

use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::Duration;

use crate::job::Encoder;

/// The packets and the frames kept between the decoder's thread and the encoder's: a 4K frame of 10 bits is 25 MB.
const PACKETS_AHEAD: usize = 16;
const FRAMES_AHEAD: usize = 6;
/// The wait for a frame before the packet is offered again.
const RETRY: Duration = Duration::from_millis(2);

/// The encoder's time base: 90 kHz, as the MPEG-TS muxer's.
pub const ENC_TB: (i32, i32) = (1, 90_000);

pub struct Pipe {
    /// The decoder works on its own thread, while this one filters and encodes, as the ffmpeg command does.
    packets: Option<SyncSender<Packet>>,
    frames: Receiver<frame::Video>,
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
    /// The frames keep their own times, off the frame rate's grid: a copy's neighbours do.
    pub exact: bool,
    /// The picture subtitle drawn on the filtered frames.
    pub pictures: Option<crate::pictures::Pictures>,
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
    pub fn new(params: ff::codec::Parameters, tb: Rational, fps: Rational, chain: String, cfg: Encoder, width: i64, height: i64) -> Result<Self, String> {
        // Decoder threads chosen by the library, as the CLI's default; a single thread decodes 4K HEVC too slowly.
        let mut ctx = Context::from_parameters(params).map_err(|e| format!("decoder: {e}"))?;
        ctx.set_threading(ff::codec::threading::Config { kind: ff::codec::threading::Type::Frame, count: 0 });
        let mut dec = ctx.decoder().video().map_err(|e| format!("decoder: {e}"))?;
        // The frames no other is made from skip the loop filter: no error spreads, and the loss is not measurable once scaled.
        dec.skip_loop_filter(ff::codec::discard::Discard::NonReference);
        let (packets, taken) = sync_channel(PACKETS_AHEAD);
        let (made, frames) = sync_channel(FRAMES_AHEAD);
        std::thread::spawn(move || decode_all(dec, &taken, &made));
        Ok(Pipe { packets: Some(packets), frames, tb, fps, chain, cfg, width, height, graph: None, enc: None, in_fmt: None, in_matrix: None, keys: Default::default(), out_tb: tb, exact: false, pictures: None })
    }

    /// Hands one packet to the decoder and returns the frames ready by now; at the end (`None`), all that are left.
    pub fn decode(&mut self, pkt: Option<Packet>) -> Vec<frame::Video> {
        let mut out = Vec::new();
        let Some(pkt) = pkt else {
            self.packets = None;
            out.extend(self.frames.iter());
            return out;
        };
        let mut waiting = Some(pkt);
        while let (Some(pkt), Some(packets)) = (waiting.take(), &self.packets) {
            match packets.try_send(pkt) {
                Ok(()) => {}
                // The decoder is full: a frame is taken from it if it has one. It may have none, and need more packets to make
                // its first: neither side waits for the other without trying its own again.
                Err(TrySendError::Full(pkt)) => {
                    waiting = Some(pkt);
                    match self.frames.recv_timeout(RETRY) {
                        Ok(frame) => out.push(frame),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
        out.extend(self.frames.try_iter());
        out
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
            pkts.extend(receive_all(enc));
        }
        self.graph = None;
        self.enc = None;
        Ok(pkts)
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
                (*c).rc_max_rate = maxrate;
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
                let enc = open_encoder(&self.cfg, self.width, self.height, self.fps, &out, self.in_matrix)?;
                // SAFETY: plain field of the open encoder's context.
                let reorder = unsafe { (*enc.as_ptr()).has_b_frames } as f64;
                if reorder != crate::REORDER_FRAMES {
                    return Err(format!("encoder holds {reorder} frames of reorder delay; the audio cuts assume {}", crate::REORDER_FRAMES));
                }
                self.enc = Some(enc);
            }
            let enc = self.enc.as_mut().unwrap();
            // As the ffmpeg command: the picture type is the encoder's choice, except at a segment start (an IDR).
            let t = out.pts().map(|pts| pts as f64 * f64::from(self.out_tb));
            if self.keys.front().is_some_and(|&key| t.is_none_or(|t| t >= key - 1e-4)) {
                out.set_kind(ff::util::picture::Type::I);
                self.keys.pop_front();
            } else {
                out.set_kind(ff::util::picture::Type::None);
            }
            if out.width() as i64 != self.width || out.height() as i64 != self.height {
                return Err(format!("frame {}x{} for an encoder of {}x{}", out.width(), out.height(), self.width, self.height));
            }
            if let (Some(pictures), Some(t)) = (self.pictures.as_mut(), t) {
                pictures.draw(&mut out, t)?;
            }
            if let (Some(t), true) = (t, self.exact) {
                out.set_pts(Some((t * f64::from(ENC_TB.1)).round() as i64));
            } else if let Some(t) = t {
                // The frame sits on the grid of the frame rate, as the CLI's constant-rate output does: a source whose
                // frames are off the grid by a few milliseconds is written on it.
                let index = (t * f64::from(self.fps)).round();
                let ticks = index * f64::from(ENC_TB.1) * f64::from(self.fps.denominator()) / f64::from(self.fps.numerator());
                out.set_pts(Some(ticks.round() as i64));
            }
            enc.send_frame(&out).map_err(|e| format!("encode: {e}"))?;
            pkts.extend(receive_all(enc));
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
        let chain = self.chain.replace("{w}", &self.width.to_string()).replace("{h}", &self.height.to_string());
        let mut g = filter::Graph::new();
        let buffer = filter::find("buffer").ok_or("no buffer filter")?;
        let sink = filter::find("buffersink").ok_or("no buffersink filter")?;
        g.add(&buffer, "in", &args).map_err(|e| format!("buffer: {e}"))?;
        g.add(&sink, "out", "").map_err(|e| format!("buffersink: {e}"))?;
        g.output("in", 0).and_then(|p| p.input("out", 0)).and_then(|p| p.parse(&chain)).map_err(|e| format!("filter chain: {e}"))?;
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
}

/// Opens libx264 at `width` x `height`. Like the ffmpeg command, the picture properties (colour range, primaries, transfer,
/// matrix, chroma location, sample aspect ratio, field order) are taken from the first filtered frame before the open.
/// The GOP is 250 frames, the command's default, with an IDR at every segment start.
/// Opens an encoder with the job's settings on a blank frame, before anything is reported, and refuses a job whose
/// encoder does not hold `REORDER_FRAMES` of reorder delay (the audio cuts depend on it).
pub fn check_reorder(cfg: &Encoder, width: i64, height: i64, fps: Rational) -> Result<(), String> {
    let blank = frame::Video::new(Pixel::YUV420P, width as u32, height as u32);
    let enc = open_encoder(cfg, width, height, fps, &blank, None)?;
    // SAFETY: plain field of the open encoder's context.
    let reorder = unsafe { (*enc.as_ptr()).has_b_frames } as f64;
    if reorder != crate::REORDER_FRAMES {
        return Err(format!("encoder holds {reorder} frames of reorder delay; the audio cuts assume {}", crate::REORDER_FRAMES));
    }
    Ok(())
}

fn open_encoder(cfg: &Encoder, width: i64, height: i64, fps: Rational, first: &frame::Video, in_matrix: Option<ff::ffi::AVColorSpace>) -> Result<encoder::Video, String> {
    let codec = encoder::find_by_name("libx264").ok_or("no libx264")?;
    let mut ctx = Context::new_with_codec(codec).encoder().video().map_err(|e| format!("encoder: {e}"))?;
    ctx.set_width(width as u32);
    ctx.set_height(height as u32);
    ctx.set_format(Pixel::YUV420P);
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
        (*c).rc_max_rate = cfg.maxrate;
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
        (*c).field_order = if (*p).interlaced_frame != 0 {
            if (*p).top_field_first != 0 { ff::ffi::AVFieldOrder::AV_FIELD_TT } else { ff::ffi::AVFieldOrder::AV_FIELD_BB }
        } else {
            ff::ffi::AVFieldOrder::AV_FIELD_PROGRESSIVE
        };
    }
    let mut opts = Dictionary::new();
    opts.set("preset", &cfg.preset);
    if let Some(crf) = cfg.crf {
        opts.set("crf", &crf.to_string());
    }
    opts.set("x264opts", &cfg.x264opts);
    opts.set("sc_threshold", "0");
    // 16 frame threads: with the host's 44 the first packet waits for ~44 frames (measured: first segment 0.5-1 s later).
    opts.set("threads", "16");
    ctx.open_as_with(codec, opts).map_err(|e| format!("open libx264: {e}"))
}

fn receive_all(enc: &mut encoder::Video) -> Vec<Packet> {
    let mut out = Vec::new();
    loop {
        let mut p = Packet::empty();
        if enc.receive_packet(&mut p).is_err() {
            break;
        }
        out.push(p);
    }
    out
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
