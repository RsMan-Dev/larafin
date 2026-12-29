//! One variant of the master playlist: its `EXT-X-STREAM-INF` line, with the codecs, sizes and ranges it announces.

use super::codecs::{dovi_codec, video_codecs};
use super::query::{Query, requested_profile};
use super::size::{resize, scaled};
use crate::hls::{Output, Plan};
use larafin_db::{MediaStream, video_color_range};

pub(crate) struct Variant<'a> {
    pub(crate) plan: &'a Plan,
    pub(crate) o: &'a Output,
    pub(crate) query: &'a Query,
    pub(crate) video: Option<&'a MediaStream>,
    pub(crate) bitrate: i64,
    pub(crate) group: bool,
    /// The picture announced for a `ladder` rung; None announces the current one.
    pub(crate) size: Option<(i64, i64)>,
}

impl Variant<'_> {
    /// `AppendPlaylist`: one `EXT-X-STREAM-INF` and its URL; `copy` and `codec` say how the video leaves.
    pub(crate) fn line(&self, copy: bool, codec: &str, level: Option<i64>, url: &str) -> String {
        self.entry(copy, codec, level, url, None)
    }

    /// `line`, with `dovi` the Dolby Vision codec string that replaces the video one.
    pub(crate) fn entry(&self, copy: bool, codec: &str, level: Option<i64>, url: &str, dovi: Option<String>) -> String {
        let mut line = format!("#EXT-X-STREAM-INF:BANDWIDTH={0},AVERAGE-BANDWIDTH={0}", self.bitrate);
        let ranges = self.video.map(video_color_range);
        if let (Some(v), Some((range, kind))) = (self.video, ranges) {
            let hlg = matches!(kind, "HLG" | "DOVIWithHLG")
                || kind == "DOVIInvalid" && v.color_transfer.as_deref() == Some("arib-std-b67");
            line += match (copy, range) {
                (true, "HDR") if hlg => ",VIDEO-RANGE=HLG",
                (true, "HDR") => ",VIDEO-RANGE=PQ",
                _ => ",VIDEO-RANGE=SDR",
            };
        }
        // The picture announced: the current one, or the rung's size a `ladder` variant carries; an encoded one as ffmpeg makes it.
        let size = self.video.and_then(|v| v.width.zip(v.height)).map(|(w, h)| {
            let size = self
                .size
                .unwrap_or_else(|| resize(w, h, self.plan.width.unwrap_or(0), self.plan.height.unwrap_or(0)));
            if copy || self.plan.exact { size } else { scaled((w, h), size) }
        });
        let video = self
            .video
            .map(|v| video_codecs(self.query, v, copy, codec, level, size))
            .unwrap_or_default();
        let audio = self
            .plan
            .audio
            .as_ref()
            .map(|a| self.audio_codecs(a))
            .unwrap_or_default();
        let codecs = [dovi.unwrap_or_else(|| video.clone()), audio]
            .into_iter()
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>()
            .join(",");
        if codecs.len() > 1 {
            line += &format!(",CODECS=\"{codecs}\"");
        }
        if let (Some(v), Some((_, kind)), true) = (self.video, ranges, copy) {
            // `AppendPlaylistSupplementalCodecsField`; shortcut: larafin never strips dynamic metadata, so no removal plan.
            let dv = match kind {
                "DOVIWithHDR10" | "DOVIWithHDR10Plus" => "db1p",
                "DOVIWithHLG" => "db4h",
                _ => "",
            };
            if kind.starts_with("DOVI") {
                if let (Some(profile), Some(level), false) = (v.dv_profile, v.dv_level, dv.is_empty()) {
                    line += &format!(",SUPPLEMENTAL-CODECS=\"{}/{dv}\"", dovi_codec(profile, level, codec));
                }
            } else if kind == "HDR10Plus" && !video.is_empty() {
                line += &format!(",SUPPLEMENTAL-CODECS=\"{video}/cdm4\"");
            }
        }
        if let Some((w, h)) = size {
            line += &format!(",RESOLUTION={w}x{h}");
        }
        if let Some(v) = self.video {
            let reference = v.average_frame_rate.filter(|r| *r < 1000.0).or(v.real_frame_rate);
            let target = if copy {
                reference
            } else {
                self.o.max_framerate.or(self.o.framerate)
            };
            if let Some(fps) = target.or(v.real_frame_rate) {
                line += &format!(",FRAME-RATE={}", (fps * 1000.0).round_ties_even() / 1000.0);
            }
        }
        if self.group {
            line += ",SUBTITLES=\"subs\"";
        }
        format!("{line}\n{url}")
    }

    /// `GetPlaylistAudioCodecs` for the codec that leaves.
    fn audio_codecs(&self, a: &MediaStream) -> String {
        let copy = self.plan.audio_codec.is_none();
        match self.plan.audio_out.as_str() {
            "aac" => {
                let profile = if copy {
                    a.profile.clone()
                } else {
                    requested_profile(self.query, "aac")
                };
                if profile.is_some_and(|p| p.eq_ignore_ascii_case("he-aac")) {
                    "mp4a.40.5"
                } else {
                    "mp4a.40.2"
                }
            }
            "mp3" => "mp4a.40.34",
            "ac3" => "ac-3",
            "eac3" => "ec-3",
            "flac" => "fLaC",
            "alac" => "alac",
            "opus" => "Opus",
            "truehd" => "mlpa",
            "dts" => "dtsc",
            _ => "",
        }
        .to_owned()
    }
}
