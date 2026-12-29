use serde_json::{Value, json};

use crate::hls::Plan;
use larafin_db::MediaStream;

/// What a command may change: the picture's box, the video's rate, and the audio, copied (None) or encoded at a rate.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setting {
    /// The video as it is in the file; its size and rate are then the file's.
    pub(crate) copy: bool,
    pub(crate) size: (i64, i64),
    pub(crate) rate: i64,
    pub(crate) audio: Option<Option<i64>>,
    /// The whole stream's rate, a copied track's included.
    pub(crate) total: i64,
    /// The picture's chain, with the text subtitle it draws (`Spec::filter`).
    pub(crate) filter: String,
}

/// The stream of a picture subtitle, which the encoder reads beside the video.
pub(crate) fn pictures(track: &MediaStream) -> Option<i64> {
    let drawn = matches!(track.codec.as_deref(), Some("PGSSUB" | "DVDSUB" | "DVBSUB" | "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle"));
    track.index.filter(|_| drawn && !track.is_external)
}

impl Setting {
    /// The setting of `plan` with what never changes in its stream; None when the encoder does not make such a stream.
    /// `source`: the file's video, and the rate of its copy in all.
    pub fn of(plan: &Plan, source: Option<&MediaStream>, whole: Option<i64>) -> Option<(Self, String)> {
        let copy = plan.copy_video;
        let fixed = plan.hevc || plan.exact || !plan.video.live() || plan.burn.as_ref().is_some_and(|(track, _)| !crate::hls::text(track) && pictures(track).is_none());
        if (fixed && !copy) || plan.fps.is_none_or(|fps| fps <= 0.0) {
            return None;
        }
        let audio = match &plan.audio {
            None => None,
            Some(track) => {
                let codec = track.codec.as_deref()?;
                if plan.sample_rate.is_some_and(|r| Some(r) != track.sample_rate) {
                    return None;
                }
                let same = plan.channels.is_none_or(|c| Some(c) == track.channels);
                match (codec, plan.audio_codec) {
                    ("ac3" | "eac3" | "aac", None) if !crate::translate::is_he_aac(Some(track)) => Some(None),
                    ("ac3" | "eac3" | "aac", Some(to)) if to == codec && same && !crate::translate::is_he_aac(Some(track)) => Some(Some(plan.audio_bitrate?)),
                    // Of a codec this server does not make: as it is, all along.
                    (_, None) if copy => Some(None),
                    // Decoded, then encoded all along: with fewer channels when the player takes fewer.
                    (from, Some(to @ ("ac3" | "eac3" | "aac"))) if from != to => Some(Some(plan.audio_bitrate?)),
                    _ => return None,
                }
            }
        };
        let heard = audio.map_or(0, |encoded| encoded.unwrap_or_else(|| crate::translate::full_audio_rate(plan)));
        let (size, rate) = if copy {
            let v = source?;
            ((v.width?, v.height?), whole.map(|whole| whole - heard).or(v.bit_rate).filter(|rate| *rate > 0).unwrap_or(i64::MAX / 4))
        } else {
            ((plan.width?, plan.height?), plan.video_bitrate?)
        };
        let setting = Setting { copy, size, rate, audio, total: rate + heard, filter: String::new() };
        // What an encoder of another codec makes is fixed for the run; a copied track's own codec is its own.
        let made = plan.audio.as_ref().filter(|a| plan.audio_codec.is_some_and(|to| a.codec.as_deref() != Some(to))).map(|_| (plan.audio_codec, plan.channels));
        // A text subtitle joins a run that goes on (`filter`); a picture one is read by the encoder from its start.
        let burnt = plan.burn.as_ref().and_then(|(track, _)| pictures(track));
        // A track that is only ever copied, or an fMP4 stream, whose header is written once, cannot join what the other way makes.
        let kept = plan.audio.as_ref().is_some_and(|a| plan.audio_codec.is_none() && !matches!(a.codec.as_deref(), Some("ac3" | "eac3" | "aac")));
        let alone = (kept, plan.fmp4.then_some((copy, audio)), plan.m2ts);
        let stable = format!("{:?}|{}|{:?}|{made:?}|{:?}|{burnt:?}|{}|{alone:?}", plan.video, plan.segment_ms, plan.audio.as_ref().and_then(|a| a.index), plan.fps, plan.keyed);
        Some((setting, stable))
    }

    fn video(&self) -> Value {
        json!({ "maxrate": self.rate, "bufsize": self.rate * 2, "width": self.size.0, "height": self.size.1 })
    }

    /// The command that turns `from` into this setting at segment `n`, and the number of its answers.
    pub(crate) fn command(&self, from: &Setting, n: i64) -> (String, usize) {
        let mut command = json!({ "from": n });
        if self.copy {
            if !from.copy {
                command["video"] = json!({ "copy": true });
            }
        } else {
            command["video"] = self.video();
            // The size opens a new encoder: named only when it changes.
            if self.filter != from.filter {
                command["video"]["filter"] = json!(self.filter);
            } else if self.size == from.size && !from.copy {
                command["video"] = json!({ "maxrate": self.rate, "bufsize": self.rate * 2 });
            }
            if from.copy {
                command["video"]["copy"] = json!(false);
            }
        }
        if let (Some(audio), false) = (&self.audio, self.audio == from.audio) {
            command["audio"] = audio.map_or(json!({ "copy": true }), |rate| json!({ "bitrate": rate }));
        }
        let answers = ["video", "audio"].iter().filter(|kind| !command[**kind].is_null()).count();
        (command.to_string(), answers)
    }
}
