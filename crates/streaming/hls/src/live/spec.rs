use std::path::{Path, PathBuf};

use laravel::str::Uuid;
use serde_json::{Value, json};

use super::registry::Runs;
use super::setting::{Setting, pictures};
use super::timing::{COPY_CLOCK, MP4_CLOCK};
use crate::hls::Plan;

/// A stream for the encoder: what `job` gets as ffmpeg's arguments.
pub(crate) struct Spec {
    pub program: String,
    pub libraries: PathBuf,
    pub item: Uuid,
    pub file: PathBuf,
    pub setting: Setting,
    pub stable: String,
    /// Where the segments of this setting are cached.
    pub dir: String,
    /// The film's time segment `n` starts at.
    pub start: f64,
    /// The sizes the stream can take, as its master playlist names them.
    pub steps: Vec<(i64, i64)>,
    /// A copy's playlist is taken over: where its segments start, from `n` on.
    pub cuts: Option<Vec<f64>>,
    pub length: f64,
    pub burst: f64,
    pub read_rate: f64,
    /// The bits the player's reserve pays for on the link as measured; None when either is not known.
    pub payable: Option<f64>,
    /// The bits per second the link carries as measured.
    pub link: Option<f64>,
    pub plan: Plan,
}

impl Spec {
    /// The picture's chain, its text subtitle drawn last, on the scaled picture.
    pub(crate) fn filter(&self) -> String {
        let scaled = self.plan.video.live_chain("{w}", "{h}");
        // The caller made sure that the subtitle's filter can be written.
        match self.plan.burn.as_ref().filter(|(track, _)| crate::hls::text(track)).and_then(|(track, rank)| crate::args::drawn(&self.file, track, *rank).ok()) {
            Some(drawn) => format!("{scaled},{drawn}"),
            None => scaled,
        }
    }

    /// An item made too slowly goes down to the stream's next step. False when it has none: decoding is what is slow, and
    /// ffmpeg's streams are lightened further (`speed`).
    pub(crate) fn fit(&mut self, runs: &Runs) -> bool {
        if self.setting.copy {
            return false;
        }
        let Some(slow) = runs.slowed.lock().unwrap().get(&self.item).copied().filter(|slow| *slow <= self.setting.size.0) else { return false };
        let Some(&size) = self.steps.iter().filter(|step| step.0 < slow).max_by_key(|step| step.0) else { return false };
        self.setting.size = size;
        true
    }

    pub(crate) fn job(&self, n: i64, out: &Path) -> Value {
        let mut video = json!({ "maxrate": self.setting.rate, "bufsize": self.setting.rate * 2 });
        if self.plan.video.hardware() {
            video["encoder"] = json!(self.plan.video.encoder);
            video["options"] = json!(self.plan.video.settings(self.setting.rate));
        } else {
            let (preset, crf) = self.plan.video.quality();
            (video["preset"], video["crf"], video["x264opts"]) = (json!(preset), json!(crf), json!(crate::hardware::X264_HLS));
        }
        let audio = self.plan.audio.as_ref().map(|track| match self.setting.audio.flatten() {
            None => json!({ "stream": track.index, "copy": true }),
            Some(rate) => json!({ "stream": track.index, "codec": self.plan.audio_codec, "bitrate": rate, "channels": self.plan.channels.or(track.channels) }),
        });
        let mut job = json!({
            "input": self.file, "start": self.start, "segment_length": self.length, "first_segment": n, "output_dir": out,
            "filter": self.setting.filter, "width": self.setting.size.0, "height": self.setting.size.1,
            "video": video,
            "read_rate": self.read_rate, "read_burst": self.burst,
        });
        if let Some(audio) = audio {
            job["audio"] = audio;
        }
        if let Some(card) = self.plan.video.card() {
            job["hardware"] = card;
        }
        if let Some(cuts) = &self.cuts {
            job["cuts"] = json!(cuts);
            job["base"] = json!(COPY_CLOCK);
        }
        if self.plan.fmp4 {
            job["container"] = json!("mp4");
            job["base"] = json!(MP4_CLOCK);
        }
        job["opening"] = json!(self.plan.opening);
        job["copy"] = json!(self.setting.copy);
        job["m2ts"] = json!(self.plan.m2ts);
        if let Some(stream) = self.plan.burn.as_ref().and_then(|(track, _)| pictures(track)) {
            job["pictures"] = json!(stream);
        }
        job
    }
}
