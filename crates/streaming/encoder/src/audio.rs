//! Audio stage. The track is either copied packet by packet, or decoded and re-encoded. A switch between the two, or a
//! new bitrate, happens at a grid point G: a multiple of the codec's frame size, from the source's first sample, so
//! that copied frames and encoded frames abut. Copied packets are kept by pts below G and encoded packets by pts in
//! [G, end). The encoder is fed from G + priming, so that its first packet lands on G (as the CLI's `grid_start`).
use ffmpeg_next as ff;
use ff::codec::{decoder, encoder, context::Context};
use ff::filter;
use ff::format::Sample;
use ff::util::format::sample::Type as SampleType;
use ff::util::channel_layout::ChannelLayout;
use ff::{frame, Packet, Rational};

/// The libavcodec encoder that makes a codec (MP3 has only libmp3lame).
pub fn encoder_name(codec: &str) -> &str {
    match codec {
        "mp3" => "libmp3lame",
        other => other,
    }
}

/// Frame size and encoder priming in samples, as src/hls/args.rs `grid_start` and `priming`.
pub fn grid(codec: &str) -> Option<(i64, i64)> {
    match codec {
        "ac3" | "eac3" => Some((1536, 256)),
        "aac" => Some((1024, 1024)),
        "mp3" => Some((1152, 0)),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Copy,
    Encode { bitrate: i64 },
}

/// One stretch of the track: from `start` (samples) to `end` (None: open).
#[derive(Clone, Debug)]
pub struct Interval {
    /// Unique within the track: packets name the interval they belong to by it.
    pub id: u64,
    pub start: i64,
    pub end: Option<i64>,
    pub mode: Mode,
}

/// An encoder for one encode interval, fed from `start + priming` up to `end + priming`.
struct Enc {
    id: u64,
    graph: filter::Graph,
    enc: encoder::Audio,
    start: i64,
    end: Option<i64>,
    flushed: bool,
    /// Added to every packet's pts: the encoder's own delay, measured on its first packet, which lands on `start`.
    shift: Option<i64>,
}

pub struct Audio {
    dec: decoder::Audio,
    /// Source time base and sample rate.
    pub tb: Rational,
    pub rate: i64,
    /// Encoder name (the source's codec for a copy).
    pub codec: String,
    /// Codec of the source track.
    pub src_codec: String,
    pub frame: i64,
    pub priming: i64,
    /// The source's channels, and the encoder's: fewer when the track is mixed down.
    from: ChannelLayout,
    layout: ChannelLayout,
    /// The decoder's sample format: planar floats for most, 32-bit integers for a lossless DTS.
    format: &'static str,
    /// The last decoded frame: its shape gives the silence that replaces a corrupt packet.
    proto: Option<frame::Audio>,
    pub intervals: Vec<Interval>,
    encs: Vec<Enc>,
    next_id: u64,
    /// Where the next decoded sample is expected in the source timeline, in samples; None before the first frame.
    expect: Option<i64>,
}

/// An encoded packet, with the start of the interval it belongs to. The caller keeps it only inside that interval.
pub struct Out {
    pub pkt: Packet,
    /// The interval the encoder runs for.
    pub id: u64,
}

/// The longest source gap (or overlap) the sample timeline bridges; a larger jump restarts it.
const MAX_FILL_SECS: i64 = 60;
/// Forward steps up to a 200th of a second (5 ms) are jitter, not a gap.
const JITTER_DIVISOR: i64 = 200;

impl Audio {
    pub fn new(params: ff::codec::Parameters, tb: Rational, codec: &str, channels: Option<i64>) -> Result<Self, String> {
        let src_codec = params.id().name().to_string();
        let ctx = Context::from_parameters(params.clone()).map_err(|e| format!("audio decoder: {e}"))?;
        let dec = ctx.decoder().audio().map_err(|e| format!("audio decoder: {e}"))?;
        // A copy is of any codec: it only needs to know how long a packet lasts.
        let own = unsafe { (*params.as_ptr()).frame_size } as i64;
        let copied = (codec == src_codec).then_some((if own > 0 { own } else { 1024 }, 0));
        let (frame, priming) = grid(codec).or(copied).ok_or(format!("audio codec {codec} is not handled: AAC, AC-3 and E-AC-3 are"))?;
        let rate = unsafe { (*params.as_ptr()).sample_rate } as i64;
        // The decoder knows its layout only after its first frame, and an encoder opened now needs it: take the channel
        // count from the stream parameters and use that count's default layout.
        let source = unsafe { (*params.as_ptr()).ch_layout.nb_channels };
        let made = channels.map_or(source, |c| c as i32);
        if made < 1 || made > source || (matches!(codec, "ac3" | "eac3") && made > 6) {
            return Err(format!("audio: {made} channels of {codec} from {source} are not handled"));
        }
        // SAFETY: a plain field of the parameters; the enum's value was set by the demuxer's probe.
        let format = Sample::from(unsafe { std::mem::transmute::<i32, ff::ffi::AVSampleFormat>((*params.as_ptr()).format) }).name();
        let (from, layout) = (ChannelLayout::default(source), ChannelLayout::default(made));
        Ok(Audio { dec, tb, rate, codec: codec.to_string(), src_codec, frame, priming, from, layout, format, intervals: Vec::new(), encs: Vec::new(), next_id: 0, expect: None, proto: None })
    }

    /// Where the first interval starts, the job's audio starting at `secs` and its first packet at sample `at`. An encoded track
    /// whose source has other frames starts on the film's own frame grid, as the ffmpeg command's (`grid_start`): every run then
    /// falls on it, and their packets abut.
    pub fn first(&self, secs: f64, at: i64) -> i64 {
        if self.copy_ok() {
            return at;
        }
        // A track that starts later than the job starts at its own first sample.
        let from = (secs * self.rate as f64).max(at as f64);
        ((from / self.frame as f64 - 1e-6).ceil() as i64).max(0) * self.frame
    }

    /// Where a copied interval starts, for a change that takes effect at or after `secs` and after the packet at sample
    /// `at` (the reader is there). With an encoder open, it starts on that encoder's frame grid: the encoder's last frame
    /// then ends where the copied audio begins.
    pub fn copy_start(&self, secs: f64, at: i64) -> i64 {
        let from = ((secs * self.rate as f64 - 1e-6).ceil() as i64).max(at);
        match self.intervals.last() {
            Some(iv) if iv.end.is_none() && matches!(iv.mode, Mode::Encode { .. }) => {
                let k = (from - iv.start + self.frame - 1).div_euclid(self.frame).max(0);
                iv.start + k * self.frame
            }
            _ => from,
        }
    }

    /// The mode of the interval holding `pts`; None before the first interval (those packets belong to the run before).
    pub fn mode_at(&self, pts: i64) -> Option<&Mode> {
        self.intervals.iter().rev().find(|iv| iv.start <= pts).map(|iv| &iv.mode)
    }

    pub fn channels(&self) -> i64 {
        self.layout.channels() as i64
    }

    /// Whether copying is possible: the source is the codec the encoder makes.
    pub fn copy_ok(&self) -> bool {
        self.src_codec == self.codec
    }

    /// Ends the open interval at `g` and starts `mode` there. Encode intervals get an encoder fed from g + priming.
    /// A second switch at the same grid point replaces the first: its interval is empty, and its encoder is dropped.
    /// An error leaves the intervals as they were: the encoder is opened before anything changes.
    pub fn switch(&mut self, g: i64, mode: Mode) -> Result<(), String> {
        if let Some(last) = self.intervals.last() {
            if g < last.start {
                return Err(format!("switch at {g} is before the open interval at {}", last.start));
            }
        }
        let id = self.next_id;
        let enc = match mode {
            Mode::Encode { bitrate } => Some(self.open_encoder(g, bitrate, id)?),
            Mode::Copy => None,
        };
        if let Some(last) = self.intervals.last() {
            if g == last.start {
                self.intervals.pop();
                self.encs.retain(|e| !(e.end.is_none() && e.start == g));
            }
        }
        if let Some(last) = self.intervals.last_mut() {
            last.end = Some(g);
        }
        if let Some(open) = self.encs.iter_mut().find(|e| e.end.is_none()) {
            open.end = Some(g);
        }
        self.next_id += 1;
        if let Some(e) = enc {
            self.encs.push(e);
        }
        self.intervals.push(Interval { id, start: g, end: None, mode });
        Ok(())
    }

    /// The mux's audio stream for the target codec: the source's parameters with the encoder's codec id, and no
    /// extradata of the source. Built before any encoder opens (an encoder opened before the first video frame crashed).
    pub fn stream_params(&self, src: &ff::codec::Parameters) -> Result<ff::codec::Parameters, String> {
        let enc = encoder::find_by_name(encoder_name(&self.codec)).ok_or(format!("no encoder {}", self.codec))?;
        let mut p = src.clone();
        // SAFETY: plain fields of a parameters struct we own.
        unsafe {
            let c = p.as_mut_ptr();
            (*c).codec_id = enc.id().into();
            ff::ffi::av_channel_layout_default(&mut (*c).ch_layout, self.layout.channels());
            // The copy owns its extradata: free it before it is dropped from the parameters.
            ff::ffi::av_free((*c).extradata as *mut std::ffi::c_void);
            (*c).extradata = std::ptr::null_mut();
            (*c).extradata_size = 0;
        }
        // Raw AAC needs its config for the muxer to write ADTS headers: AAC-LC for this rate and layout.
        if self.codec == "aac" {
            let asc = aac_asc(self.rate, self.layout.channels()).ok_or("no AAC config for this rate and layout")?;
            // SAFETY: a buffer of the codec's size plus padding, owned by the parameters from here on (freed with them).
            unsafe {
                let c = p.as_mut_ptr();
                let buf = ff::ffi::av_mallocz(2 + ff::ffi::AV_INPUT_BUFFER_PADDING_SIZE as usize) as *mut u8;
                std::ptr::copy_nonoverlapping(asc.as_ptr(), buf, 2);
                (*c).extradata = buf;
                (*c).extradata_size = 2;
            }
        }
        Ok(p)
    }

    /// The interval with this id.
    pub fn interval_by_id(&self, id: u64) -> Option<&Interval> {
        self.intervals.iter().find(|iv| iv.id == id)
    }

    /// Decodes one source packet into frames.
    pub fn decode(&mut self, pkt: Option<&Packet>) -> Result<Vec<frame::Audio>, String> {
        match pkt {
            Some(p) => self.dec.send_packet(p).map_err(|e| format!("audio decode: {e}"))?,
            None => self.dec.send_eof().map_err(|e| format!("audio decode eof: {e}"))?,
        }
        let mut out = Vec::new();
        loop {
            let mut f = frame::Audio::empty();
            if self.dec.receive_frame(&mut f).is_err() {
                break;
            }
            self.proto = Some(f.clone());
            out.push(f);
        }
        Ok(out)
    }

    /// A frame of `n` silent samples in the shape of the last decoded frame. None before any frame.
    fn blank(&self, n: usize) -> Option<frame::Audio> {
        let p = self.proto.as_ref()?;
        let mut f = frame::Audio::new(p.format(), n, p.channel_layout());
        f.set_rate(p.rate());
        for i in 0..f.planes() {
            f.data_mut(i).fill(0);
        }
        Some(f)
    }

    /// One frame of silence in place of a corrupt packet, at sample position `pts`. None before any frame.
    pub fn silence(&self, pts: i64) -> Option<frame::Audio> {
        let n = self.proto.as_ref()?.samples();
        let mut f = self.blank(n)?;
        // `feed` takes pts in the source time base: the sample position converted back to it.
        f.set_pts(Some((pts as f64 / self.rate as f64 / f64::from(self.tb)).round() as i64));
        Some(f)
    }

    /// Feeds a decoded frame on the sample-count timeline. A gap in the source of up to a minute is filled with silence,
    /// an overlap is cut back to where the timeline is, and a larger jump restarts the timeline at the frame.
    pub fn feed(&mut self, f: &frame::Audio) -> Result<Vec<Out>, String> {
        let Some(pts) = f.pts() else { return Ok(Vec::new()) };
        let n = f.samples() as i64;
        let p = (pts as f64 * f64::from(self.tb) * self.rate as f64).round() as i64;
        let mut out = Vec::new();
        let mut at = p;
        if let Some(x) = self.expect {
            let d = p - x;
            if d.abs() <= self.rate * MAX_FILL_SECS {
                // A step of a few milliseconds is the source's timestamp rounding (MP3 in milliseconds): the frame follows the
                // sample count, so the encoder's input stays contiguous.
                if d > self.rate / JITTER_DIVISOR {
                    let step = self.proto.as_ref().map(|f| f.samples() as i64).unwrap_or(0).max(1);
                    let mut g = x;
                    while g < p {
                        let k = (p - g).min(step);
                        let mut s = self.blank(k as usize).ok_or("gap before any audio frame")?;
                        s.set_pts(Some(g));
                        out.extend(self.feed_at(&s, g)?);
                        g += k;
                    }
                } else {
                    at = x;
                }
            }
        }
        self.expect = Some(at + n);
        out.extend(self.feed_at(f, at)?);
        Ok(out)
    }

    /// Hands a frame at sample position `at` to the encoders that are open, and returns what they produced. An encoder
    /// whose end has been passed is flushed instead.
    fn feed_at(&mut self, f: &frame::Audio, at: i64) -> Result<Vec<Out>, String> {
        let mut out = Vec::new();
        for e in self.encs.iter_mut().filter(|e| !e.flushed) {
            if e.end.is_some_and(|end| at >= end + self.priming) {
                out.extend(flush(e)?);
                continue;
            }
            let mut g = e.graph.get("in").unwrap();
            let mut fr = f.clone();
            fr.set_pts(Some(at));
            // The same channels in the same order, under the layout's name the encoder was opened with (5.1 and 5.1(side)).
            fr.set_channel_layout(self.from);
            g.source().add(&fr).map_err(|e| format!("audio filter in: {e}"))?;
            out.extend(drain(e)?);
        }
        // A flushed encoder has nothing left to take: its graph and codec context are freed here, not kept to the end.
        self.encs.retain(|e| !e.flushed);
        Ok(out)
    }

    /// End of input: flush every encoder that is still open.
    pub fn finish(&mut self) -> Result<Vec<Out>, String> {
        let mut out = Vec::new();
        for e in self.encs.iter_mut().filter(|e| !e.flushed) {
            out.extend(flush(e)?);
        }
        self.encs.retain(|e| !e.flushed);
        Ok(out)
    }

    /// Whether an encoder has output still to come for samples before its interval's end: it flushes once the input has
    /// passed the end and its priming.
    pub fn draining(&self) -> bool {
        self.encs.iter().any(|e| !e.flushed && e.end.is_some())
    }

    /// Whether an encoder still has samples to take (its interval is open or not yet flushed).
    pub fn busy(&self) -> bool {
        self.encs.iter().any(|e| !e.flushed)
    }

    fn open_encoder(&self, g: i64, bitrate: i64, id: u64) -> Result<Enc, String> {
        let name = &self.codec;
        let codec = encoder::find_by_name(encoder_name(name)).ok_or(format!("no encoder {name}"))?;
        let mut ctx = Context::new_with_codec(codec).encoder().audio().map_err(|e| format!("audio encoder: {e}"))?;
        ctx.set_rate(self.rate as i32);
        ctx.set_channel_layout(self.layout);
        ctx.set_format(Sample::F32(SampleType::Planar));
        ctx.set_time_base(Rational::new(1, self.rate as i32));
        ctx.set_bit_rate(bitrate as usize);
        let enc = ctx.open_as(codec).map_err(|e| format!("open {name}: {e}"))?;
        let args = format!(
            "time_base=1/{}:sample_rate={}:sample_fmt={}:channel_layout=0x{:x}",
            self.rate,
            self.rate,
            self.format,
            self.from.bits()
        );
        let spec = format!(
            "aformat=sample_fmts=fltp:sample_rates={}:channel_layouts=0x{:x},atrim=start_pts={}, asetnsamples=n={}:p=0",
            self.rate,
            self.layout.bits(),
            g + self.priming,
            self.frame
        );
        let mut graph = filter::Graph::new();
        let abuffer = filter::find("abuffer").ok_or("no abuffer")?;
        let sink = filter::find("abuffersink").ok_or("no abuffersink")?;
        graph.add(&abuffer, "in", &args).map_err(|e| format!("abuffer: {e}"))?;
        graph.add(&sink, "out", "").map_err(|e| format!("abuffersink: {e}"))?;
        graph.output("in", 0).and_then(|p| p.input("out", 0)).and_then(|p| p.parse(&spec)).map_err(|e| format!("audio chain: {e}"))?;
        graph.validate().map_err(|e| format!("audio graph: {e}"))?;
        Ok(Enc { id, graph, enc, start: g, end: None, flushed: false, shift: None })
    }
}

fn drain(e: &mut Enc) -> Result<Vec<Out>, String> {
    let mut out = Vec::new();
    loop {
        let mut fr = frame::Audio::empty();
        if e.graph.get("out").unwrap().sink().frame(&mut fr).is_err() {
            break;
        }
        e.enc.send_frame(&fr).map_err(|er| format!("audio encode: {er}"))?;
        out.extend(packets(e));
    }
    Ok(out)
}

fn flush(e: &mut Enc) -> Result<Vec<Out>, String> {
    let mut out = drain_inner_flush(e)?;
    e.enc.send_eof().map_err(|er| format!("audio encoder eof: {er}"))?;
    out.extend(packets(e));
    e.flushed = true;
    Ok(out)
}

fn drain_inner_flush(e: &mut Enc) -> Result<Vec<Out>, String> {
    e.graph.get("in").unwrap().source().flush().map_err(|er| format!("audio filter flush: {er}"))?;
    drain(e)
}

fn packets(e: &mut Enc) -> Vec<Out> {
    let mut out = Vec::new();
    loop {
        let mut p = Packet::empty();
        if e.enc.receive_packet(&mut p).is_err() {
            break;
        }
        let pts = p.pts().unwrap_or(e.start);
        let shift = *e.shift.get_or_insert(e.start - pts);
        p.set_pts(Some(pts + shift));
        p.set_dts(p.dts().map(|d| d + shift));
        out.push(Out { pkt: p, id: e.id });
    }
    out
}

/// The two-byte AudioSpecificConfig of AAC-LC: object type 2, the sampling frequency index, the channel configuration.
fn aac_asc(rate: i64, channels: i32) -> Option<[u8; 2]> {
    const RATES: [i64; 12] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000];
    let idx = RATES.iter().position(|&r| r == rate)? as u16;
    // Channel configurations 1 to 6, and 7 for 8 channels (7.1); a 7-channel layout has none.
    let ch = match channels {
        1..=6 => channels,
        8 => 7,
        _ => return None,
    };
    let v = (2u16 << 11) | (idx << 7) | ((ch as u16) << 3);
    Some(v.to_be_bytes())
}
