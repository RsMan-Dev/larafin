//! larafin-encoder: one transcode per playback, from a seek point to the end of the file (or `until`), writing HLS
//! MPEG-TS segments. Video bitrate and picture size change at segment boundaries while it runs; audio is copied or
//! re-encoded at grid points, in the same process, so that no audio frame is lost or doubled at a switch.
#[macro_use]
mod say;
mod audio;
mod gpu;
mod control;
mod job;
mod pictures;
mod segments;
mod video;

use ffmpeg_next as ff;
use ff::media;
use ff::{codec, format, Packet, Rational};
use std::collections::{BTreeMap, VecDeque};
use std::io::BufReader;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use audio::{Audio, Mode, Out};
use control::{AudioChange, Command, VideoChange};
use job::Job;
use segments::Segments;
use video::Pipe;

/// The time between two reports of the progress.
const TELL_EVERY: Duration = Duration::from_millis(500);

/// Tolerance for a timestamp that sits on a segment boundary.
const EPS: f64 = 1e-6;
/// Audio closes a segment this long after its end, while an encoder may still hold packets of it.
const AUDIO_MARGIN: f64 = 0.1;

/// The seconds before its start from which an audio track of another codec is fed to the encoder, which drops what comes before.
const AUDIO_EARLY: f64 = 0.25;

/// An audio packet waiting for the first encoder: a segment's video parameters are set once the encoder opens.
struct Queued {
    seg: i64,
    pkt: Packet,
    tb: Rational,
}

struct Run {
    job: Job,
    t0: Instant,
    length: f64,
    /// The time of the last frame taken, in ticks.
    last_frame: Option<i64>,
    /// Where the segments are cut.
    cuts: Cuts,
    /// The last segment `until` reaches: audio after the last cut is still part of it, as the ffmpeg command's last segment.
    last_seg: Option<i64>,
    /// Where a copied audio track starts: the first packet at or after it is the segment's first.
    first_audio: f64,
    /// The file's start time in seconds: taken off every packet of every stream, so the film starts at 0 for all of them.
    file_start: f64,
    from: i64,
    vidx: usize,
    tb_v: Rational,
    vpipe: Pipe,
    /// The video goes out as it is in the file.
    copying: bool,
    pend_copy: BTreeMap<i64, bool>,
    /// The first segment of the encoding under way: a frame shown before the key frame it starts on is the copy's.
    encoded_from: i64,
    /// The dts of the last copied packet, in ticks.
    copied: Option<i64>,
    /// The file's own video parameters.
    source: codec::Parameters,
    audio: Option<Audio>,
    /// The last audio packet read, kept until the next one is (`dated`).
    last_audio: Option<Packet>,
    /// The first audio interval, opened at the first audio packet.
    initial: Option<Mode>,
    aidx: Option<usize>,
    tb_a: Rational,
    /// A copied track's first packet and its packets' length, in seconds (`on_grid`).
    grid: Option<(f64, f64)>,
    seg: Segments,
    /// Last video segment fed to the encoder.
    cur_seg: i64,
    /// Segment of the last packet read from the input (either stream).
    read_seg: i64,
    /// Segments below this are complete on the video side.
    video_done: i64,
    /// Read position of the audio, seconds.
    audio_at: f64,
    /// Copied audio packets waiting for the output of the encoder before them.
    held: VecDeque<(i64, Packet)>,
    /// The end, in seconds, of the last audio packet written: a switch never starts before it.
    audio_end: f64,
    /// The dts, in seconds, of the last audio packet written: the muxer needs each dts above the one before.
    audio_last_dts: f64,
    /// Audio packets not written because their dts is not above the last one; the largest gap and overlap between packets.
    dropped_audio: u64,
    max_gap: f64,
    max_overlap: f64,
    queue: VecDeque<Queued>,
    /// Pending changes, by the segment they apply from: one per segment and kind, the last command wins.
    pend_size: BTreeMap<i64, (i64, i64)>,
    pend_rate: BTreeMap<i64, (i64, i64)>,
    /// Chains to come, each with a size of the same segment.
    pend_filter: BTreeMap<i64, String>,
    pend_audio: BTreeMap<i64, Mode>,
    /// The last audio switch applied: its segment, its grid point and its mode.
    applied_audio: Option<(i64, i64, Mode)>,
    segments_done: usize,
    /// When the progress was last told.
    told: Instant,
}

fn seg_of(t: f64, length: f64) -> i64 {
    (t / length + EPS).floor() as i64
}

/// Frames of reorder delay that the encoder holds (libx264 at veryfast: two B-frames); checked when the encoder opens.
pub const REORDER_FRAMES: f64 = 2.0;

/// Seconds a seek starts before the job's start (see `Run::new`).
const SEEK_PREROLL: f64 = 2.0;

/// Where the segments are cut, as the ffmpeg command cuts them: a key frame at the first frame at or after the job's start,
/// then one at each whole segment length from there. A segment's audio starts at its key frame's dts, which is the key
/// frame's pts less the reorder delay.
#[derive(Clone)]
struct Cuts {
    /// The cuts of a copy taken over, in seconds, and the frames they are at: they follow no rule.
    given: Option<std::rc::Rc<(Vec<f64>, Vec<i64>)>>,
    from: i64,
    /// The first frame.
    anchor: i64,
    /// Where the cuts count from, not rounded: a segment is not always a whole number of frames, and every run must cut where
    /// the one it takes over from would have.
    origin: f64,
    per_seg: f64,
    fps: f64,
    /// What the container rounds a frame's time by, in ticks: a frame this close before a cut is on it.
    rounding: f64,
}

impl Cuts {
    fn new(from: i64, start: f64, length: f64, fps: f64, tb: Rational, given: Option<Vec<f64>>) -> Self {
        let rounding = (f64::from(tb) * TICKS * 0.6).max(1.0);
        let given = given.map(|at| {
            let frames: Vec<i64> = at.iter().map(|&t| tick(t)).collect();
            std::rc::Rc::new((at, frames))
        });
        if let Some(anchor) = given.as_ref().map(|g| g.1[0]) {
            return Cuts { given, from, anchor, origin: anchor as f64, per_seg: length * TICKS, fps, rounding };
        }
        Cuts { given, from, anchor: (start * TICKS - rounding).ceil() as i64, origin: start * TICKS, per_seg: length * TICKS, fps, rounding }
    }

    /// Where segment `from + k` starts: its key frame is the first frame from there on, in ticks.
    fn key(&self, k: i64) -> i64 {
        (self.origin + k as f64 * self.per_seg - self.rounding).ceil() as i64
    }

    /// The segment of the frame at tick `j`.
    fn frame_seg(&self, j: i64) -> i64 {
        if let Some(given) = &self.given {
            return self.from + (given.1.partition_point(|&key| key <= j) as i64 - 1).max(0);
        }
        let mut k = ((j as f64 - self.origin) / self.per_seg).floor() as i64;
        while k > 0 && self.key(k) > j {
            k -= 1;
        }
        while self.key(k + 1) <= j {
            k += 1;
        }
        self.from + k.max(0)
    }

    /// Where segment `n`'s audio starts, in seconds of the film.
    fn audio_cut(&self, n: i64) -> f64 {
        if let Some(given) = &self.given {
            return given.0.get((n - self.from).max(0) as usize).map_or(f64::INFINITY, |t| t - REORDER_FRAMES / self.fps);
        }
        self.key(n - self.from) as f64 / TICKS - REORDER_FRAMES / self.fps
    }

    /// The segment of the audio at `t` seconds: the last cut at or before it, and the first segment before any cut.
    fn audio_seg(&self, t: f64) -> i64 {
        if let Some(given) = &self.given {
            return self.from + (given.0.partition_point(|&cut| cut - REORDER_FRAMES / self.fps <= t + EPS) as i64 - 1).max(0);
        }
        let x = (t + REORDER_FRAMES / self.fps) * TICKS;
        let mut k = ((x - self.origin) / self.per_seg).floor() as i64;
        while k > 0 && self.key(k) as f64 > x {
            k -= 1;
        }
        while self.key(k + 1) as f64 <= x {
            k += 1;
        }
        self.from + k.max(0)
    }
}

/// A frame's own time names it, in ticks of the encoder's clock: the rate a file declares may be wrong (23.81 for 23.976, from a
/// frame length kept in milliseconds), and a frame lost or moved with it.
const TICKS: f64 = video::ENC_TB.1 as f64;

fn tick(t: f64) -> i64 {
    (t * TICKS).round() as i64
}

/// The file's start time in seconds (the container's, not a stream's); 0 when it has none.
fn file_start_of(ictx: &format::context::Input) -> f64 {
    // SAFETY: plain field of the open input's context, read-only.
    let t = unsafe { (*ictx.as_ptr()).start_time };
    if t == i64::MIN { 0.0 } else { t as f64 / 1e6 }
}

/// Takes the file's start time off a packet's timestamps, in the packet's own time base, so every stream of a file is
/// on the same film timeline (the CLI's `-start_at_zero`, one offset for the file).
fn unshift(pkt: &mut Packet, file_start: f64, tb: Rational) {
    let ticks = (file_start * f64::from(tb.denominator()) / f64::from(tb.numerator())).round() as i64;
    if ticks == 0 {
        return;
    }
    if let Some(p) = pkt.pts() {
        pkt.set_pts(Some(p - ticks));
    }
    if let Some(d) = pkt.dts() {
        pkt.set_dts(Some(d - ticks));
    }
}

fn secs(ts: Option<i64>, tb: Rational) -> Option<f64> {
    ts.map(|t| t as f64 * f64::from(tb))
}

/// The box the picture fits in: the filter makes its sides even.
fn check_size(w: i64, h: i64) -> Result<(), String> {
    if !(2..=4096).contains(&w) || !(2..=4096).contains(&h) {
        return Err(format!("size {w}x{h}: each side is from 2 to 4096"));
    }
    Ok(())
}

/// VBV rate and buffer: above 0 when given.
fn check_rate(maxrate: Option<i64>, bufsize: Option<i64>) -> Result<(), String> {
    for (name, v) in [("maxrate", maxrate), ("bufsize", bufsize)] {
        if v.is_some_and(|x| x <= 0) {
            return Err(format!("{name} must be above 0"));
        }
    }
    Ok(())
}

/// Opens the film. The list of a disc's main title names parts of files, which ffmpeg refuses unless told otherwise.
fn open(input: &str) -> Result<format::context::Input, ff::Error> {
    if !input.ends_with(".ffconcat") {
        return format::input(input);
    }
    let mut options = ff::Dictionary::new();
    options.set("safe", "0");
    options.set("protocol_whitelist", "file,concat,subfile,crypto,data");
    format::input_with_dictionary(input, options)
}

impl Run {
    fn new(job: &Job) -> Result<(Self, format::context::Input), String> {
        job::check(job)?;
        let mut ictx = open(&job.input).map_err(|e| format!("open input: {e}"))?;
        let vstream = ictx.streams().best(media::Type::Video).ok_or("no video stream")?;
        let (vidx, tb_v, fps) = (vstream.index(), vstream.time_base(), vstream.avg_frame_rate());
        let vparams = vstream.parameters();
        if job.video.software() && !job.copy {
            video::check_reorder(&job.video, job.width & !1, job.height & !1, fps)?;
        }
        let length = job.segment_length;
        let from = job.first_segment;
        let file_start = file_start_of(&ictx);
        let cuts = Cuts::new(from, job.start, length, f64::from(fps), tb_v, job.cuts.clone());
        // Accurate seek: decoding starts at the key frame before `start`; frames before the cut are dropped.
        // A TS seek lands at or after its target, so it starts SEEK_PREROLL earlier; the frames before the start are dropped.
        let ts = ((job.start + file_start - SEEK_PREROLL).max(0.0) * 1e6) as i64;
        let first_audio = cuts.audio_cut(from).max(0.0);
        let (width, height) = unsafe { ((*vparams.as_ptr()).width, (*vparams.as_ptr()).height) };
        let mut vpipe = Pipe::new(vparams.clone(), tb_v, fps, job.filter.clone(), job.video.clone(), job.width, job.height, job.hardware.as_ref(), job.mp4());
        // A copy keeps its own header, and a fragmented MP4 has one for the whole stream.
        vpipe.opening = job.opening.filter(|_| !job.mp4());
        if let Some(stream) = job.pictures {
            let params = ictx.stream(stream).ok_or("no such subtitle stream")?.parameters();
            vpipe.pictures = Some(pictures::Pictures::new(&params, (width, height))?);
        }
        let mut seg = Segments::new(job.output_dir.clone().into(), job.base, job.mp4(), job.m2ts);
        let (mut audio, mut aidx, mut tb_a) = (None, None, tb_v);
        let (mut initial, mut grid) = (None, None);
        if let Some(aj) = job.audio.as_ref() {
            let s = ictx.stream(aj.stream).ok_or("no such audio stream")?;
            let (tb, params) = (s.time_base(), s.parameters());
            let src = params.id().name().to_string();
            let target = if aj.copy { src.clone() } else { aj.codec.clone().ok_or("audio: codec needed to encode")? };
            if !aj.copy && aj.bitrate.is_none() {
                return Err("audio: bitrate needed to encode".into());
            }
            // MP3 timestamps are not contiguous within 0.1 ms (steps up to 0.86 ms), so no MP3 audio is taken here.
            if src == "mp3" && target == "mp3" && !aj.copy {
                return Err("audio: MP3 audio is not handled here (its timestamps are not contiguous); the server keeps the ffmpeg command".into());
            }
            let a = Audio::new(params.clone(), tb, &target, aj.channels.filter(|_| !aj.copy))?;
            if aj.sample_rate.is_some_and(|r| r != a.rate) {
                return Err("audio: the sample rate is the source's".into());
            }
            // The encoder's packets of another codec's frames would not fall on the copied track's: no way back to a copy.
            if !aj.copy && a.channels() != unsafe { (*params.as_ptr()).ch_layout.nb_channels } as i64 && a.copy_ok() {
                return Err("audio: a track mixed down in its own codec is not handled".into());
            }
            if aj.copy && !a.copy_ok() {
                return Err(format!("audio: copy needs the encoder's codec {target}, the source is {src}"));
            }
            let mode = if aj.copy { Mode::Copy } else { Mode::Encode { bitrate: aj.bitrate.unwrap() } };
            // The mux's audio stream: the source's parameters for a copy, the target codec's otherwise.
            let aparams = if aj.copy { params } else { a.stream_params(&params)? };
            if let Some(start) = secs(Some(s.start_time()).filter(|&t| t != i64::MIN), tb).filter(|_| a.copy_ok()) {
                grid = Some((start - file_start, a.frame as f64 / a.rate as f64));
            }
            seg.set_audio(aparams);
            // Copy and encode both start at the first packet at or after `first_audio`, the ffmpeg command's audio start.
            initial = Some(mode);
            audio = Some(a);
            aidx = Some(aj.stream);
            tb_a = tb;
        }
        // A seek to the file's start would skip the packets before the first key frame, so the file is read from its start.
        if ts > 0 {
            ictx.seek(ts, ..ts).map_err(|e| format!("seek: {e}"))?;
        }
        let run = Run {
            job: job.clone(),
            t0: Instant::now(),
            length,
            cuts,
            last_frame: None,
            last_seg: job.until.map(|u| ((u - 1e-6) / length).floor() as i64),
            first_audio,
            file_start,
            from,
            vidx,
            tb_v,
            vpipe,
            copying: job.copy,
            pend_copy: BTreeMap::new(),
            encoded_from: from,
            copied: None,
            source: vparams,
            audio,
            last_audio: None,
            initial,
            aidx,
            tb_a,
            grid,
            seg,
            cur_seg: from - 1,
            read_seg: from - 1,
            video_done: from,
            audio_at: 0.0,
            held: VecDeque::new(),
            audio_end: 0.0,
            audio_last_dts: f64::NEG_INFINITY,
            dropped_audio: 0,
            max_gap: 0.0,
            max_overlap: 0.0,
            queue: VecDeque::new(),
            pend_size: BTreeMap::new(),
            pend_rate: BTreeMap::new(),
            pend_filter: BTreeMap::new(),
            pend_audio: BTreeMap::new(),
            applied_audio: None,
            segments_done: 0,
            told: Instant::now(),
        };
        Ok((run, ictx))
    }

    fn ms(&self) -> u128 {
        self.t0.elapsed().as_millis()
    }

    /// A command from stdin. Each change applies from its segment, or from the next one not started yet. A video and an
    /// audio change in one command both apply. A change for a segment that already has one of its kind replaces it.
    fn accept(&mut self, c: Command) {
        if c.video.is_none() && c.audio.is_none() {
            say!("{{\"ok\":false,\"error\":\"no video or audio change\"}}");
            return;
        }
        if let Some(v) = c.video {
            self.accept_video(v, c.from);
        }
        if let Some(a) = c.audio {
            self.accept_audio(a, c.from);
        }
    }

    fn apply_from(&self, from: i64) -> i64 {
        from.max(self.cur_seg + 1).max(self.read_seg + 1)
    }

    fn accept_video(&mut self, v: VideoChange, from: i64) {
        let apply = self.apply_from(from);
        if let Err(e) = check_rate(v.maxrate, v.bufsize) {
            say!("{{\"ok\":false,\"error\":{:?}}}", e);
            return;
        }
        if let Some(copy) = v.copy {
            if self.job.cuts.is_none() || self.job.mp4() {
                say!("{{\"ok\":false,\"error\":\"a copy and an encoding share a stream in MPEG-TS, cut at the file's key frames\"}}");
                return;
            }
            self.pend_copy.insert(apply, copy);
        }
        let size = match (v.width, v.height) {
            (None, None) => None,
            (Some(w), Some(h)) => {
                if let Err(e) = check_size(w, h) {
                    say!("{{\"ok\":false,\"error\":{:?}}}", e);
                    return;
                }
                if !self.job.filter.contains("{w}") || !self.job.filter.contains("{h}") {
                    say!("{{\"ok\":false,\"error\":\"size change: the job's filter has no {{w}} and {{h}}\"}}");
                    return;
                }
                Some((w, h))
            }
            _ => {
                say!("{{\"ok\":false,\"error\":\"size needs both width and height\"}}");
                return;
            }
        };
        if let Some(filter) = v.filter {
            if let Err(e) = job::check_filter(&filter).and(size.map(drop).ok_or("a filter needs its size".to_owned())) {
                say!("{{\"ok\":false,\"error\":{:?}}}", e);
                return;
            }
            self.pend_filter.insert(apply, filter);
        }
        if let Some(crf) = v.crf {
            // The encoder reads crf when it opens: this applies from the next size change.
            self.vpipe.set_crf(crf);
        }
        if let Some((w, h)) = size {
            if let Some((ow, oh)) = self.pend_size.insert(apply, (w, h)) {
                say!("{{\"superseded\":\"video_size\",\"applies_from\":{apply},\"width\":{ow},\"height\":{oh}}}");
            }
        }
        if v.maxrate.is_some() || v.bufsize.is_some() {
            // Based on the last pending rate before this segment, or on the open encoder's.
            let (cur_max, cur_buf) = match self.pend_rate.range(..=apply).next_back() {
                Some((_, &r)) => r,
                None => self.vpipe.rate(),
            };
            let rate = (v.maxrate.unwrap_or(cur_max), v.bufsize.unwrap_or(cur_buf));
            if let Some((om, ob)) = self.pend_rate.insert(apply, rate) {
                say!("{{\"superseded\":\"video_rate\",\"applies_from\":{apply},\"maxrate\":{om},\"bufsize\":{ob}}}");
            }
        }
        say!("{{\"ok\":true,\"applies_from\":{apply}}}");
    }

    fn accept_audio(&mut self, a: AudioChange, from: i64) {
        let apply = self.apply_from(from);
        let Some(au) = self.audio.as_ref() else {
            say!("{{\"ok\":false,\"error\":\"no audio track\"}}");
            return;
        };
        if au.src_codec == "mp3" && au.copy_ok() {
            say!("{{\"ok\":false,\"error\":\"audio: MP3 audio is not handled here; the current audio is unchanged\"}}");
            return;
        }
        let mode = match (a.copy, a.bitrate) {
            (Some(true), _) if au.copy_ok() => Mode::Copy,
            (Some(true), _) => {
                say!("{{\"ok\":false,\"error\":\"copy needs the source codec\"}}");
                return;
            }
            (_, Some(b)) if b > 0 => Mode::Encode { bitrate: b },
            _ => {
                say!("{{\"ok\":false,\"error\":\"audio: copy, or a bitrate above 0\"}}");
                return;
            }
        };
        // The pending list is ordered by segment: this change replaces every pending one from its segment on.
        let later: Vec<i64> = self.pend_audio.range(apply..).map(|(k, _)| *k).collect();
        for k in later {
            let old = self.pend_audio.remove(&k).unwrap();
            say!("{{\"superseded\":\"audio\",\"applies_from\":{k},\"was\":{:?}}}", format!("{old:?}"));
        }
        // A segment already switched: its grid point stands, and the new mode replaces the open interval, if the audio
        // has not reached that point yet. Past it, the change is refused, not made.
        if let Some((a_apply, a_g, _)) = self.applied_audio.clone() {
            if apply <= a_apply {
                let at = (self.audio_at * au.rate as f64).round() as i64;
                if at >= a_g {
                    say!("{{\"ok\":false,\"error\":\"audio: the switch at {a_g} has already been passed\",\"applies_from\":{apply}}}");
                    return;
                }
                let au = self.audio.as_mut().unwrap();
                match au.switch(a_g, mode.clone()) {
                    Ok(()) => {
                        self.applied_audio = Some((a_apply, a_g, mode));
                        say!("{{\"superseded\":\"audio\",\"applies_from\":{apply},\"audio_grid\":{a_g}}}");
                        say!("{{\"ok\":true,\"applies_from\":{apply},\"audio_grid\":{a_g}}}");
                    }
                    Err(e) => say!("{{\"ok\":false,\"error\":{:?}}}", format!("audio: {e}")),
                }
                return;
            }
        }
        // The grid point the change is planned for; the switch itself lands on the packet or grid point at or after it.
        let g = (self.cuts.audio_cut(apply) * au.rate as f64).ceil() as i64;
        self.pend_audio.insert(apply, mode);
        say!("{{\"ok\":true,\"applies_from\":{apply},\"audio_grid\":{g}}}");
    }

    /// One video packet: written as it is, or decoded and each frame handed on.
    fn video_packet(&mut self, pkt: Packet) -> Result<(), String> {
        let at = secs(pkt.pts().or(pkt.dts()), self.tb_v);
        if let (true, Some(t)) = (pkt.is_key(), at) {
            self.change_way(self.cuts.frame_seg(tick(t) + self.cuts.rounding as i64))?;
        }
        if self.copying {
            return self.copy_packet(pkt);
        }
        for f in self.vpipe.decode(Some(pkt))? {
            self.on_frame(&f)?;
        }
        Ok(())
    }

    /// Goes from a copy to an encoding, or back, at the key frame of the file that starts segment `s`.
    fn change_way(&mut self, s: i64) -> Result<(), String> {
        while let Some((&apply, &copy)) = self.pend_copy.first_key_value() {
            if s < apply {
                break;
            }
            self.pend_copy.pop_first();
            if copy == self.copying {
                continue;
            }
            if copy {
                // What the decoder and the encoder still hold is of the segments before.
                for f in self.vpipe.decode(None)? {
                    self.on_frame(&f)?;
                }
                let pkts = self.vpipe.finish()?;
                self.route_video(pkts)?;
                self.copied = None;
            } else {
                self.encoded_from = s;
            }
            self.copying = copy;
        }
        Ok(())
    }

    /// A copied packet: it is of the segment its key frame starts, whatever its own time (a frame shown before the key frame
    /// but coded after it goes with it).
    fn copy_packet(&mut self, mut pkt: Packet) -> Result<(), String> {
        let ticks = |t: Option<i64>| secs(t, self.tb_v).map(tick);
        let Some(pts) = ticks(pkt.pts().or(pkt.dts())) else { return Ok(()) };
        let near = pts + self.cuts.rounding as i64;
        if self.copied.is_none() && (!pkt.is_key() || near < self.cuts.anchor) {
            return Ok(());
        }
        if pkt.is_key() {
            self.cur_seg = self.cur_seg.max(self.cuts.frame_seg(near));
        }
        if self.past_until(pts as f64 / TICKS) {
            return Ok(());
        }
        let frame = TICKS / self.cuts.fps;
        // SAFETY: a plain field of parameters we own.
        let held = unsafe { (*self.source.as_ptr()).video_delay } as f64;
        // A container that keeps the times shown only (Matroska) may leave the first decode times out.
        let dts = ticks(pkt.dts()).unwrap_or_else(|| self.copied.map_or(pts - (held * frame) as i64, |last| last + 1));
        let dts = dts.min(pts).max(self.copied.map_or(i64::MIN, |last| last + 1));
        self.copied = Some(dts);
        let lasts = secs(Some(pkt.duration()).filter(|d| *d > 0), self.tb_v).map_or(frame, |d| d * TICKS);
        pkt.set_pts(Some(pts.max(dts)));
        pkt.set_dts(Some(dts));
        pkt.set_duration(lasts.round() as i64);
        self.seg.video_params = Some(self.source.clone());
        self.video_done = self.video_done.max(self.cur_seg);
        self.seg.write_video(self.cur_seg, pkt)?;
        self.flush_queue(false)?;
        if self.told.elapsed() >= TELL_EVERY {
            self.told = Instant::now();
            say!("{{\"at\":{:.3}}}", dts as f64 / TICKS);
        }
        self.close_ready()
    }

    fn on_frame(&mut self, f: &ff::frame::Video) -> Result<(), String> {
        let Some(t) = secs(f.pts(), self.tb_v) else { return Ok(()) };
        let j = tick(t);
        // The seek lands at or before the job's start: the frames before its first frame are decoded, not written.
        if j < self.cuts.anchor {
            return Ok(());
        }
        if self.last_frame.is_some_and(|l| j <= l) {
            return Ok(());
        }
        // The cuts count from the first picture, as ffmpeg's do: a film's may come a frame or more after its start. A run that
        // starts later cuts where the others do.
        let late = (j - self.cuts.anchor) as f64 >= TICKS / self.cuts.fps;
        if self.last_frame.is_none() && self.cuts.given.is_none() && self.from == 0 && late {
            self.cuts.anchor = j;
            self.cuts.origin = j as f64;
        }
        self.last_frame = Some(j);
        let s = self.cuts.frame_seg(j);
        if s < self.encoded_from {
            return Ok(());
        }
        while let Some((&apply, &(w, h))) = self.pend_size.first_key_value() {
            if s < apply {
                break;
            }
            self.pend_size.pop_first();
            // The old size ends here: its encoder is flushed, and the next frame opens one at the new size.
            let pkts = self.vpipe.finish()?;
            self.route_video(pkts)?;
            if let Some(chain) = self.pend_filter.remove(&apply) {
                self.vpipe.set_chain(chain);
            }
            self.vpipe.resize(w, h);
        }
        while let Some((&apply, &(max, buf))) = self.pend_rate.first_key_value() {
            if s < apply {
                break;
            }
            self.pend_rate.pop_first();
            if self.job.video.reopens() {
                let pkts = self.vpipe.finish()?;
                self.route_video(pkts)?;
            }
            self.vpipe.set_rate(max, buf);
        }
        let key = s != self.cur_seg;
        if key {
            self.cur_seg = s;
        }
        let pkts = self.vpipe.encode(f, key)?;
        // A filter may keep the first frame back (a deinterlacer): the encoder opens on the first that comes out.
        if let Some(encoder) = self.vpipe.encoder() {
            self.seg.video_params = Some(codec::Parameters::from(&**encoder));
            self.seg.opening = self.vpipe.opening_header();
        }
        self.route_video(pkts)
    }

    fn route_video(&mut self, pkts: Vec<Packet>) -> Result<(), String> {
        for p in pkts {
            let pts = p.pts().unwrap_or(0);
            let dts = p.dts().unwrap_or(pts);
            if self.past_until(pts as f64 / 90_000.0) {
                continue;
            }
            let s = self.cuts.frame_seg(pts);
            // A packet with dts in segment d means every packet below d has been emitted: segments below d are complete.
            let d = self.cuts.frame_seg(dts);
            self.video_done = self.video_done.max(d);
            self.seg.write_video(s, p)?;
            self.flush_queue(false)?;
            // The film's time reached: the server knows the speed from it, well before a segment is whole.
            if self.told.elapsed() >= TELL_EVERY {
                self.told = Instant::now();
                say!("{{\"at\":{:.3}}}", dts as f64 / TICKS);
            }
        }
        self.close_ready()
    }

    /// One audio packet from the input. A copied packet goes out once, with its own timestamp; an encoded track is fed
    /// from the decoded frames. The packet's own position decides which of the two its interval is.
    fn audio_packet(&mut self, pkt: Packet) -> Result<(), String> {
        let Some(t) = secs(pkt.pts().or(pkt.dts()), self.tb_a) else { return Ok(()) };
        // Which side of a cut the packet is on is judged on the grid; its own time is what is written.
        let (raw, t) = (t, self.on_grid(t));
        self.audio_at = t;
        let Some(au) = self.audio.as_mut() else { return Ok(()) };
        // The first interval opens at the first packet at or after the job's audio start, copied and encoded alike. The seek
        // lands on the key frame before, seconds earlier: the packets up to there only warm the decoder up.
        let at = (raw * au.rate as f64).round() as i64;
        // One of another codec opens a little before: its frames do not start where the encoder's do.
        let early = if au.copy_ok() { 0.0 } else { AUDIO_EARLY };
        if t >= self.first_audio - early - EPS {
            if let Some(mode) = self.initial.take() {
                let g = au.first(self.first_audio, at);
                au.switch(g, mode)?;
            }
        }
        // A pending audio change takes effect at its cut, on the first packet at or after it. An encoded interval starts on
        // that packet; a copied one on the frame grid of the encoder before it, so the two meet without overlap.
        while let Some((&apply, _)) = self.pend_audio.first_key_value() {
            if t < self.cuts.audio_cut(apply) {
                break;
            }
            let (_, mode) = self.pend_audio.pop_first().unwrap();
            let g = match mode {
                Mode::Encode { .. } if au.copy_ok() => at,
                Mode::Encode { .. } | Mode::Copy => au.copy_start(self.cuts.audio_cut(apply), at),
            };
            match au.switch(g, mode.clone()) {
                Ok(()) => self.applied_audio = Some((apply, g, mode)),
                Err(e) => say!("{{\"ok\":false,\"error\":{:?},\"applies_from\":{apply}}}", format!("audio: {e}")),
            }
        }
        // A copied stretch starts on the encoder's grid, and the source's packet for it may be rounded to just before: a packet
        // belongs where all but its first quarter is, or neither would have it.
        let copy = matches!(au.mode_at(at + au.frame / 4), Some(Mode::Copy));
        // A corrupt packet is logged and replaced by one frame of silence where it sits, so the grid holds. Copied, it passes.
        let frames = match au.decode(Some(&pkt)) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("larafin-encoder: {e}: packet at {at} replaced by silence");
                au.silence(at).into_iter().collect()
            }
        };
        let mut outs = Vec::new();
        for f in &frames {
            outs.extend(au.feed(f)?);
        }
        // The encoder's output of the interval before comes first: a copied packet waits behind it.
        self.route_audio(outs)?;
        if copy && !self.past_until(t) {
            let s = self.audio_segment(t).max(self.from);
            self.held.push_back((s, pkt));
        }
        self.release_held()?;
        self.close_ready()
    }

    /// The audio packet read before `next`, which tells whether its time holds: when a DVD packet starts right where a frame
    /// does, ffmpeg gives that frame's time to the one before too, and one of the two was lost.
    fn dated(&mut self, next: Option<Packet>) -> Option<Packet> {
        let mut last = std::mem::replace(&mut self.last_audio, next)?;
        let after = self.last_audio.as_ref().and_then(|next| next.pts());
        if let (Some(at), Some(after)) = (last.pts(), after) {
            if at == after && last.duration() > 0 {
                last.set_pts(Some(at - last.duration()));
                last.set_dts(last.dts().map(|d| d - last.duration()));
            }
        }
        Some(last)
    }

    /// Copied packets go out once no encoder still has output to come before them: an encoder flushes its tail
    /// (up to its end) only as the input passes the end plus its priming.
    fn release_held(&mut self) -> Result<(), String> {
        if self.audio.as_ref().is_some_and(|a| a.draining()) {
            return Ok(());
        }
        while let Some((s, pkt)) = self.held.pop_front() {
            self.emit_audio(s, pkt, self.tb_a)?;
        }
        Ok(())
    }

    /// Encoded audio: kept only inside its interval, written with its 1/rate time base.
    fn route_audio(&mut self, outs: Vec<Out>) -> Result<(), String> {
        for o in outs {
            let Some(pts) = o.pkt.pts() else { continue };
            if self.past_until(pts as f64 / self.audio.as_ref().unwrap().rate as f64) {
                continue;
            }
            let Some(iv) = self.audio.as_ref().and_then(|a| a.interval_by_id(o.id).cloned()) else { continue };
            if pts < iv.start || iv.end.is_some_and(|e| pts >= e) {
                continue;
            }
            let rate = self.audio.as_ref().unwrap().rate;
            let s = self.audio_segment(pts as f64 / rate as f64);
            self.emit_audio(s, o.pkt, Rational::new(1, rate as i32))?;
        }
        Ok(())
    }

    /// Whether `t` (seconds of the film) is at or past the job's `until`: the output ends before it, as the CLI's `-to`.
    fn past_until(&self, t: f64) -> bool {
        self.job.until.is_some_and(|u| t >= u)
    }

    /// The time of a packet of the source's codec, without its container's rounding, at most a tick of the track: Matroska keeps
    /// milliseconds, and an AAC packet lasts 21.33 of them. Further off, it is past a hole of the track: its time is its own. On a cut to a hair, a run copying it and the run before, encoding it, each left it to the other.
    fn on_grid(&self, t: f64) -> f64 {
        self.grid.map(|(start, frame)| start + ((t - start) / frame).round() * frame).filter(|on| (on - t).abs() <= f64::from(self.tb_a) * 1.01).unwrap_or(t)
    }

    /// The segment an audio packet at `t` seconds belongs to: its cut's segment, but not past the last one.
    fn audio_segment(&self, t: f64) -> i64 {
        let s = self.cuts.audio_seg(self.on_grid(t));
        self.last_seg.map_or(s, |l| s.min(l))
    }

    fn emit_audio(&mut self, seg: i64, pkt: Packet, tb: Rational) -> Result<(), String> {
        // The segment opens with its video, whose parameters it needs: a copy's or the encoder's.
        if !self.seg.has(seg) {
            self.queue.push_back(Queued { seg, pkt, tb });
            return Ok(());
        }
        self.write_audio(seg, pkt, tb)
    }

    /// Writes one audio packet to the muxer. A packet whose dts is not above the last one written is dropped and counted:
    /// the muxer refuses it, and the output would end.
    fn write_audio(&mut self, seg: i64, pkt: Packet, tb: Rational) -> Result<(), String> {
        let dts = secs(pkt.dts().or(pkt.pts()), tb).unwrap_or(0.0);
        if dts <= self.audio_last_dts {
            self.dropped_audio += 1;
            eprintln!("larafin-encoder: audio packet at {dts:.6} s dropped: not above the last dts {:.6} s", self.audio_last_dts);
            return Ok(());
        }
        let frame = self.audio.as_ref().map_or(0.0, |a| a.frame as f64 / a.rate as f64);
        let pts = secs(pkt.pts().or(pkt.dts()), tb).unwrap_or(dts);
        if self.audio_end > 0.0 {
            // Measured between consecutive packets written: a positive gap is silence, a negative one an overlap.
            let d = pts - self.audio_end;
            self.max_gap = self.max_gap.max(d);
            self.max_overlap = self.max_overlap.max(-d);
        }
        self.audio_last_dts = dts;
        self.audio_end = pts + frame;
        self.seg.write_audio(seg, pkt, tb)
    }

    /// Writes the audio that waited for its segment's video; at the end (`all`), what has none.
    fn flush_queue(&mut self, all: bool) -> Result<(), String> {
        while self.queue.front().is_some_and(|q| all || self.seg.has(q.seg) || q.seg < self.video_done) {
            let Some(q) = self.queue.pop_front() else { break };
            self.write_audio(q.seg, q.pkt, q.tb)?;
        }
        Ok(())
    }

    fn close_ready(&mut self) -> Result<(), String> {
        let audio_at = match self.audio.as_ref() {
            Some(a) => Some(self.audio_at - if a.busy() { AUDIO_MARGIN } else { 0.0 }),
            None => None,
        };
        let cuts = self.cuts.clone();
        let cut = move |n: i64| cuts.audio_cut(n);
        for s in self.seg.close_ready(self.video_done, audio_at, &cut)? {
            self.report(s);
        }
        Ok(())
    }

    fn report(&mut self, s: i64) {
        self.segments_done += 1;
        say!("segment {s} done t={}ms", self.ms());
    }

    /// End of the input: flush decoders, encoders and muxers.
    fn finish(&mut self) -> Result<(), String> {
        for f in self.vpipe.decode(None)? {
            self.on_frame(&f)?;
        }
        let pkts = self.vpipe.finish()?;
        self.route_video(pkts)?;
        if let Some(last) = self.dated(None) {
            self.audio_packet(last)?;
        }
        if self.audio.is_some() {
            let frames = self.audio.as_mut().unwrap().decode(None)?;
            let mut outs = Vec::new();
            for f in &frames {
                outs.extend(self.audio.as_mut().unwrap().feed(f)?);
            }
            outs.extend(self.audio.as_mut().unwrap().finish()?);
            self.route_audio(outs)?;
        }
        self.release_held()?;
        self.video_done = i64::MAX;
        self.flush_queue(self.seg.video_params.is_some())?;
        for s in self.seg.close_all()? {
            self.report(s);
        }
        eprintln!("larafin-encoder: stats: dropped audio packets {}, largest gap {:.6} s, largest overlap {:.6} s", self.dropped_audio, self.max_gap, self.max_overlap);
        Ok(())
    }

    /// `-readrate` with an initial burst: waits while the media read is ahead of the rate.
    fn pace(&self, media_t: f64) -> bool {
        let wall = self.t0.elapsed().as_secs_f64();
        media_t - self.job.start - self.job.read_burst > self.job.read_rate * wall
    }
}

/// Set by SIGTERM and SIGINT: the packet loop stops, and the segment being written is dropped.
static TERMINATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_terminate(_: i32) {
    TERMINATED.store(true, std::sync::atomic::Ordering::SeqCst);
}

extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

fn main() {
    // SIGKILL cannot be caught: the temporary file of a killed run is removed when its folder is next opened.
    unsafe {
        signal(2, on_terminate);
        signal(15, on_terminate);
    }
    if let Err(e) = real_main() {
        eprintln!("larafin-encoder: {e}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<(), String> {
    ff::init().map_err(|e| format!("init: {e}"))?;
    // As the ffmpeg command's default: the encoder's banner (its settings) is logged at info.
    ff::util::log::set_level(ff::util::log::Level::Info);
    let mut stdin = BufReader::new(std::io::stdin());
    let argv_job = std::env::args().nth(1);
    let job = job::read(argv_job, || {
        let mut line = String::new();
        std::io::BufRead::read_line(&mut stdin, &mut line).ok();
        line
    })?;
    say::start();
    let commands: Receiver<Result<Command, String>> = control::spawn(stdin);
    let (mut run, mut ictx) = Run::new(&job)?;
    say!("{{\"ready\":true,\"first_segment\":{},\"width\":{},\"height\":{}}}", job.first_segment, job.width, job.height);
    let result = pump(&mut run, &mut ictx, &commands);
    if let Err(e) = result {
        // A segment still being written is not whole: drop its temporary file.
        run.seg.abort();
        return Err(e);
    }
    Ok(())
}

fn pump(run: &mut Run, ictx: &mut format::context::Input, commands: &Receiver<Result<Command, String>>) -> Result<(), String> {
    let until = run.job.until;
    for (stream, mut pkt) in ictx.packets() {
        if TERMINATED.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("terminated: stopping".into());
        }
        let idx = stream.index();
        let tb = stream.time_base();
        unshift(&mut pkt, run.file_start, tb);
        // Audio before the film's time zero is dropped, as the ffmpeg command's audio input seek drops it.
        if Some(idx) == run.aidx && pkt.pts().is_some_and(|p| p < 0) {
            continue;
        }
        let media_t = secs(pkt.dts().or(pkt.pts()), tb).unwrap_or(0.0);
        // A packet's dts is ahead of its pts by the reorder delay: the frames before `until` are kept until their pts says so.
        if until.is_some_and(|u| media_t >= u + 1.0) {
            break;
        }
        let read = if run.cuts.given.is_some() { run.cuts.frame_seg(tick(media_t)) } else { seg_of(media_t, run.length) };
        run.read_seg = run.read_seg.max(read);
        loop {
            match commands.try_recv() {
                Ok(Ok(c)) => run.accept(c),
                Ok(Err(e)) => say!("{{\"ok\":false,\"error\":{:?}}}", e),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                // The server closed our stdin: it is gone, so stop.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err("stdin closed: stopping".into()),
            }
        }
        while run.pace(media_t) {
            std::thread::sleep(Duration::from_millis(10));
            match commands.try_recv() {
                Ok(Ok(c)) => run.accept(c),
                Ok(Err(e)) => say!("{{\"ok\":false,\"error\":{:?}}}", e),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err("stdin closed: stopping".into()),
            }
        }
        if idx == run.vidx {
            run.video_packet(pkt)?;
        } else if Some(idx) == run.aidx {
            if let Some(pkt) = run.dated(Some(pkt)) {
                run.audio_packet(pkt)?;
            }
        } else if Some(idx) == run.job.pictures {
            if let (Some(pictures), Some(t)) = (run.vpipe.pictures.as_mut(), secs(pkt.pts().or(pkt.dts()), tb)) {
                pictures.packet(&pkt, t);
            }
        }
    }
    run.finish()?;
    say!("finished segments={}", run.segments_done);
    Ok(())
}
