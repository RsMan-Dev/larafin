//! Segment stage: one muxer per segment, MPEG-TS or fragmented MP4, written as `<n>.ts.tmp` and renamed to `<n>.ts` when whole.
//! A segment closes once its video is complete (the encoder has emitted a packet of a later segment) and the
//! audio has been read past its end, so audio packets of the old segment are never lost to a closed file.
use ffmpeg_next as ff;
use ff::{codec, format, Packet, Rational};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::video::ENC_TB;

/// The output timeline's base, unless the job names one: every packet of every stream is written this many seconds after its
/// film time, as the CLI's.
const BASE_SECS: f64 = 10.0;

/// Adds the output base to a packet's timestamps, in the packet's time base.
fn with_base(pkt: &mut Packet, tb: Rational, base: f64) {
    let ticks = (base * f64::from(tb.denominator()) / f64::from(tb.numerator())).round() as i64;
    if let Some(p) = pkt.pts() {
        pkt.set_pts(Some(p + ticks));
    }
    if let Some(d) = pkt.dts() {
        pkt.set_dts(Some(d + ticks));
    }
}

struct Mux {
    out: format::context::Output,
    audio_tb: Option<Rational>,
    video_tb: Rational,
}

pub struct Segments {
    dir: PathBuf,
    mp4: bool,
    m2ts: bool,
    open: BTreeMap<i64, Mux>,
    /// Encoder parameters for the video stream of a new segment.
    pub video_params: Option<codec::Parameters>,
    /// What a segment's first picture comes behind (`Pipe::opening_header`).
    pub opening: Option<std::sync::Arc<[u8]>>,
    /// Audio stream parameters and time base, when audio is copied.
    audio: Option<(codec::Parameters, Rational)>,
    /// The last continuity counter written for each PID, over the segments closed so far.
    cc: std::collections::HashMap<u16, u8>,
    base: f64,
}

impl Segments {
    pub fn new(dir: PathBuf, base: Option<f64>, mp4: bool, m2ts: bool) -> Self {
        // Temporary files left by a run that was killed: they are not whole, and no run writes them any more.
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().ends_with(".tmp") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Segments { dir, mp4, m2ts, open: BTreeMap::new(), video_params: None, opening: None, audio: None, cc: Default::default(), base: base.unwrap_or(BASE_SECS) }
    }

    pub fn set_audio(&mut self, params: codec::Parameters) {
        self.audio = Some((params, Rational::new(1, 1)));
    }

    /// Whether the segment is being written: its video has come, which settles its codec's parameters.
    pub fn has(&self, seg: i64) -> bool {
        self.open.contains_key(&seg)
    }

    pub fn write_video(&mut self, seg: i64, mut pkt: Packet) -> Result<(), String> {
        let base = self.base;
        if let Some(sets) = self.opening.as_ref().filter(|_| pkt.is_key() && !self.has(seg)) {
            let own = pkt.size();
            pkt.grow(sets.len());
            let data = pkt.data_mut().ok_or("an empty key frame")?;
            data.copy_within(..own, sets.len());
            data[..sets.len()].copy_from_slice(sets);
        }
        let m = self.mux(seg)?;
        pkt.set_stream(0);
        with_base(&mut pkt, Rational::new(ENC_TB.0, ENC_TB.1), base);
        pkt.rescale_ts(ENC_TB, m.video_tb);
        pkt.write_interleaved(&mut m.out).map_err(|e| format!("mux video: {e}"))
    }

    /// `src_tb`: the time base of the packet's pts (the source's for a copy, 1/rate for an encoded packet).
    pub fn write_audio(&mut self, seg: i64, mut pkt: Packet, src_tb: Rational) -> Result<(), String> {
        let base = self.base;
        let m = self.mux(seg)?;
        let dst = m.audio_tb.ok_or("no audio stream in segment")?;
        pkt.set_stream(1);
        with_base(&mut pkt, src_tb, base);
        pkt.rescale_ts(src_tb, dst);
        pkt.write_interleaved(&mut m.out).map_err(|e| format!("mux audio: {e}"))
    }

    /// Closes every open segment below `video_done` whose audio has been read to its end (`audio_at` seconds; None when
    /// there is no audio). Returns the numbers of the segments closed.
    /// `cut(n)`: where segment `n`'s audio starts, in seconds.
    pub fn close_ready(&mut self, video_done: i64, audio_at: Option<f64>, cut: &dyn Fn(i64) -> f64) -> Result<Vec<i64>, String> {
        let ready: Vec<i64> = self
            .open
            .keys()
            .copied()
            .filter(|&s| s < video_done && audio_at.map_or(true, |a| a >= cut(s + 1) - 1e-6))
            .collect();
        for &s in &ready {
            self.close(s)?;
        }
        Ok(ready)
    }

    pub fn close_all(&mut self) -> Result<Vec<i64>, String> {
        let all: Vec<i64> = self.open.keys().copied().collect();
        for &s in &all {
            self.close(s)?;
        }
        Ok(all)
    }

    /// Closes a segment, after its continuity counters are made to follow the previous segment's, as the CLI's HLS muxer
    /// writes them: a player reading the segments in order sees no counter jump at a boundary.
    fn close(&mut self, seg: i64) -> Result<(), String> {
        let mut m = self.open.remove(&seg).ok_or("segment not open")?;
        m.out.write_trailer().map_err(|e| format!("trailer {seg}: {e}"))?;
        drop(m);
        let tmp = self.tmp(seg);
        if !self.mp4 {
            let mut bytes = std::fs::read(&tmp).map_err(|e| format!("read {seg}: {e}"))?;
            continue_counters(&mut bytes, if self.m2ts { 192 } else { 188 }, &mut self.cc);
            std::fs::write(&tmp, &bytes).map_err(|e| format!("write {seg}: {e}"))?;
        }
        std::fs::rename(&tmp, self.path(seg)).map_err(|e| format!("rename {seg}: {e}"))
    }

    fn mux(&mut self, seg: i64) -> Result<&mut Mux, String> {
        if !self.open.contains_key(&seg) {
            let m = self.open_mux(seg)?;
            self.open.insert(seg, m);
        }
        Ok(self.open.get_mut(&seg).unwrap())
    }

    fn open_mux(&self, seg: i64) -> Result<Mux, String> {
        let mut out = format::output_as(&self.tmp(seg), if self.mp4 { "mp4" } else { "mpegts" }).map_err(|e| format!("open {seg}: {e}"))?;
        let vparams = self.video_params.clone().ok_or("no video parameters")?;
        for (params, kind) in [Some((vparams, "video")), self.audio.as_ref().map(|a| (a.0.clone(), "audio"))].into_iter().flatten() {
            // SAFETY: a stream of the context we own; no codec is needed, as nothing is encoded through it.
            if unsafe { ff::ffi::avformat_new_stream(out.as_mut_ptr(), std::ptr::null()) }.is_null() {
                return Err(format!("add {kind}: out of memory"));
            }
            let last = out.nb_streams() as usize - 1;
            let mut st = out.stream_mut(last).ok_or("no stream")?;
            let hevc = params.id() == codec::Id::HEVC;
            st.set_parameters(params);
            // SAFETY: a plain field of the stream's own parameters. The tag is the source container's: the muxer finds its own,
            // but Apple's players take HEVC under `hvc1` alone.
            unsafe { (*(*st.as_mut_ptr()).codecpar).codec_tag = if hevc && self.mp4 { u32::from_le_bytes(*b"hvc1") } else { 0 } };
            if last == 0 {
                st.set_time_base(ENC_TB);
            }
        }
        // max_delay 0 on the format context: the muxer's own delay offset would otherwise be added to some streams and not others. The output base is added by `with_base`, to every packet alike.
        // SAFETY: plain fields of the format context we own, set before its header is written.
        unsafe {
            (*out.as_mut_ptr()).max_delay = 0;
            (*out.as_mut_ptr()).avoid_negative_ts = ff::ffi::AVFMT_AVOID_NEG_TS_DISABLED;
        }
        let mut options = ff::Dictionary::new();
        if self.mp4 {
            // The header waits for the first packets, as AC-3's needs them. Each segment is whole by itself, with no edit list to
            // move the picture against the sound.
            options.set("movflags", "+frag_keyframe+empty_moov+default_base_moof+frag_discont+skip_sidx+delay_moov");
            options.set("use_editlist", "0");
        } else if self.m2ts {
            options.set("mpegts_m2ts_mode", "1");
        }
        out.write_header_with(options).map_err(|e| format!("header {seg}: {e}"))?;
        let video_tb = out.stream(0).unwrap().time_base();
        let audio_tb = out.stream(1).map(|s| s.time_base());
        Ok(Mux { out, audio_tb, video_tb })
    }

    fn tmp(&self, seg: i64) -> PathBuf {
        self.dir.join(format!("{seg}.{}.tmp", self.ext()))
    }

    fn path(&self, seg: i64) -> PathBuf {
        self.dir.join(format!("{seg}.{}", self.ext()))
    }

    fn ext(&self) -> &'static str {
        if self.mp4 { "mp4" } else { "ts" }
    }
}

impl Segments {
    /// Drops the temporary files of the segments still open, after an error: they are not whole.
    pub fn abort(&mut self) {
        for s in std::mem::take(&mut self.open).into_keys() {
            let _ = std::fs::remove_file(self.tmp(s));
        }
    }
}

/// Sets the continuity counter of every packet that carries a payload to one more than the previous such packet's on its
/// PID (`last` holds those counters across segments). Packets without a payload do not count, as in the TS standard.
fn continue_counters(bytes: &mut [u8], size: usize, last: &mut std::collections::HashMap<u16, u8>) {
    for pkt in bytes.chunks_exact_mut(size) {
        // A Blu-ray's packets have four bytes of their own first.
        let pkt = &mut pkt[size - 188..];
        if pkt[0] != 0x47 || (pkt[3] >> 4) & 1 == 0 {
            continue;
        }
        let pid = (u16::from(pkt[1] & 0x1f) << 8) | u16::from(pkt[2]);
        let cc = last.get(&pid).map_or(pkt[3] & 0xf, |l| (l + 1) & 0xf);
        pkt[3] = (pkt[3] & 0xf0) | cc;
        last.insert(pid, cc);
    }
}
