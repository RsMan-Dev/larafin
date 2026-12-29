//! The decided stream: what the client plays, and the options its URL carries.

use larafin_media_source::MediaSourceJson;

use crate::audio::default_audio;
use crate::profile::{DeviceProfile, ProfileCondition};

pub(crate) const RANGE_TYPES: [&str; 13] = [
    "Unknown", "SDR", "HDR10", "HLG", "DOVI", "DOVIWithHDR10", "DOVIWithHLG", "DOVIWithSDR", "DOVIWithEL", "DOVIWithHDR10Plus", "DOVIWithELHDR10Plus",
    "DOVIInvalid", "HDR10Plus",
];

/// Ordered as Jellyfin's `PlayMethod`, so the best method sorts last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    #[default]
    Transcode,
    DirectStream,
    DirectPlay,
}

/// What the client asked for in its `PlaybackInfo` request.
pub struct Choice<'a> {
    pub profile: &'a DeviceProfile,
    pub audio_stream_index: Option<i64>,
    pub subtitle_stream_index: Option<i64>,
    /// The request's limit, else the profile's `MaxStreamingBitrate`: a stall cap may lower it.
    pub max_bitrate: Option<i64>,
    /// The max the device asked for itself. The audio is sized to it, so a cap takes only the video.
    pub asked_bitrate: Option<i64>,
    pub max_audio_channels: Option<i64>,
    pub enable_direct_play: bool,
    pub enable_direct_stream: bool,
    pub allow_video_stream_copy: bool,
    pub allow_audio_stream_copy: bool,
    pub always_burn: bool,
    /// Why the default audio track was picked: the user's language preference, the file's default flag.
    pub by_language: bool,
    pub by_default: bool,
}

/// The decided stream: Jellyfin's `StreamInfo`, enough to write its URL.
#[derive(Debug, Default)]
pub struct Plan {
    pub method: Method,
    pub container: Option<String>,
    pub protocol: Option<String>,
    pub video_codecs: Vec<String>,
    pub audio_codecs: Vec<String>,
    pub audio_stream_index: Option<i64>,
    pub subtitle_stream_index: Option<i64>,
    pub subtitle_method: String,
    pub subtitle_format: Option<String>,
    pub subtitle_codecs: Vec<String>,
    pub always_burn: bool,
    pub video_bitrate: Option<i64>,
    pub audio_bitrate: Option<i64>,
    pub audio_sample_rate: Option<i64>,
    pub max_framerate: Option<f32>,
    pub max_width: Option<i64>,
    pub max_height: Option<i64>,
    pub segment_length: Option<i64>,
    pub min_segments: Option<i64>,
    pub require_non_anamorphic: bool,
    pub require_avc: bool,
    pub enable_subtitles_in_manifest: bool,
    pub enable_mpegts_m2ts_mode: bool,
    pub estimate_content_length: bool,
    pub copy_timestamps: bool,
    pub enable_audio_vbr_encoding: bool,
    pub transcode_seek_info: Option<String>,
    pub transcoding_max_audio_channels: Option<i64>,
    pub global_max_audio_channels: Option<i64>,
    /// Codec options such as `hevc-level`, in the order they were first set.
    pub options: Vec<(String, String)>,
    pub reasons: u32,
}

pub(crate) fn key(qualifier: Option<&str>, name: &str) -> String {
    match qualifier.filter(|q| !q.is_empty()) {
        Some(q) => format!("{q}-{name}"),
        None => name.to_owned(),
    }
}

pub(crate) fn eq(a: Option<&str>, b: Option<&str>) -> bool {
    a.unwrap_or_default().eq_ignore_ascii_case(b.unwrap_or_default())
}

/// Jellyfin's `Math.Min`/plain set for a numeric condition; it has no way to express `GreaterThanEqual`.
pub(crate) fn bounded<T: PartialOrd + Copy>(op: &str, n: T, current: Option<T>) -> Option<T> {
    match op {
        "Equals" => Some(n),
        "LessThanEqual" => Some(current.map_or(n, |c| if c < n { c } else { n })),
        _ => None,
    }
}

impl Plan {
    pub fn is_direct_stream(&self) -> bool {
        self.method != Method::Transcode
    }

    pub fn set_option(&mut self, qualifier: Option<&str>, name: &str, value: String) {
        let key = key(qualifier, name);
        match self.options.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            Some(option) => option.1 = value,
            None => self.options.push((key, value)),
        }
    }

    pub fn option(&self, qualifier: Option<&str>, name: &str) -> Option<&str> {
        let get = |key: &str| self.options.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty());
        qualifier.filter(|q| !q.is_empty()).and_then(|q| get(&format!("{q}-{name}"))).or_else(|| get(name))
    }

    fn parsed<T: std::str::FromStr>(&self, qualifier: Option<&str>, name: &str) -> Option<T> {
        self.option(qualifier, name).and_then(|v| v.parse().ok())
    }

    pub fn target_audio_channels(&self, codec: Option<&str>) -> Option<i64> {
        let default = self.global_max_audio_channels.or(self.transcoding_max_audio_channels);
        match self.option(codec, "audiochannels") {
            None => default,
            Some(v) => v.parse::<i64>().ok().map_or(default, |n| Some(default.map_or(n, |d| n.min(d)))),
        }
    }

    pub fn target_audio_codecs(&self, source: &MediaSourceJson) -> Vec<String> {
        let input = default_audio(source, self.audio_stream_index).and_then(|s| s.codec.clone());
        if self.is_direct_stream() {
            return input.into_iter().collect();
        }
        match self.audio_codecs.iter().find(|c| eq(Some(c), input.as_deref())) {
            Some(codec) => vec![codec.clone()].into_iter().filter(|c| !c.is_empty()).collect(),
            None => self.audio_codecs.clone(),
        }
    }

    /// Jellyfin's `ApplyTranscodingConditions`: a codec profile's limits become target options.
    pub fn apply_conditions(&mut self, conditions: &[ProfileCondition], qualifier: Option<&str>) {
        let qualified = qualifier.filter(|q| !q.is_empty());
        for c in conditions {
            let Some(value) = c.value.as_deref().filter(|v| !v.is_empty()) else { continue };
            let op = c.condition.as_str();
            if op == "GreaterThanEqual" {
                continue;
            }
            let int = value.trim().parse::<i64>().ok();
            let flag = value.trim().to_ascii_lowercase().parse::<bool>().ok();
            let list = |trim: bool| value.split('|').map(|v| if trim { v.trim() } else { v }).filter(|v| !v.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            match c.property.as_str() {
                "AudioBitrate" => self.audio_bitrate = int.and_then(|n| bounded(op, n, self.audio_bitrate)).or(self.audio_bitrate),
                "AudioSampleRate" => self.audio_sample_rate = int.and_then(|n| bounded(op, n, self.audio_sample_rate)).or(self.audio_sample_rate),
                "Height" => self.max_height = int.and_then(|n| bounded(op, n, self.max_height)).or(self.max_height),
                "Width" => self.max_width = int.and_then(|n| bounded(op, n, self.max_width)).or(self.max_width),
                "VideoBitrate" => self.video_bitrate = int.and_then(|n| bounded(op, n, self.video_bitrate)).or(self.video_bitrate),
                "VideoFramerate" => {
                    let n = value.trim().parse::<f32>().ok();
                    self.max_framerate = n.and_then(|n| bounded(op, n, self.max_framerate)).or(self.max_framerate);
                }
                "AudioChannels" => self.set_bounded(qualifier, "audiochannels", op, int, self.target_audio_channels(qualifier)),
                "RefFrames" => self.set_bounded(qualifier, "maxrefframes", op, int, self.parsed(qualifier, "maxrefframes")),
                "VideoBitDepth" => self.set_bounded(qualifier, "videobitdepth", op, int, self.parsed(qualifier, "videobitdepth")),
                "IsAvc" => self.require_avc |= flag.is_some_and(|f| (f && op == "Equals") || (!f && op == "NotEquals")),
                "IsAnamorphic" => self.require_non_anamorphic |= flag.is_some_and(|f| (f && op == "Equals") || (!f && op == "NotEquals")),
                "IsInterlaced" => {
                    if flag.is_some_and(|f| (!f && op == "Equals") || (f && op == "NotEquals")) {
                        self.set_option(qualifier, "deinterlace", "true".to_owned());
                    }
                }
                "VideoLevel" if qualified.is_some() => {
                    let current = self.parsed::<f64>(qualifier, "level");
                    if let Some(level) = int.and_then(|n| bounded(op, n as f64, current)) {
                        self.set_option(qualifier, "level", level.to_string());
                    }
                }
                "VideoProfile" if qualified.is_some() => self.set_list(qualifier, "profile", op, list(false), false),
                "VideoCodecTag" if qualified.is_some() => self.set_list(qualifier, "codectag", op, list(true), true),
                "VideoRangeType" if qualified.is_some() => {
                    let values = list(true);
                    if op == "NotEquals" {
                        let rest = RANGE_TYPES.iter().filter(|r| !values.iter().any(|v| v == *r)).copied().collect::<Vec<_>>();
                        self.set_option(qualifier, "rangetype", rest.join(","));
                    } else {
                        self.set_list(qualifier, "rangetype", op, values, true);
                    }
                }
                _ => {}
            }
        }
    }

    fn set_bounded(&mut self, qualifier: Option<&str>, name: &str, op: &str, n: Option<i64>, current: Option<i64>) {
        if let Some(v) = n.and_then(|n| bounded(op, n, current)) {
            self.set_option(qualifier, name, v.to_string());
        }
    }

    /// `Equals` sets the list; `EqualsAny` keeps the current value when it is one of them.
    fn set_list(&mut self, qualifier: Option<&str>, name: &str, op: &str, values: Vec<String>, any_case: bool) {
        let value = match op {
            "Equals" => values.join(","),
            "EqualsAny" => match self.option(qualifier, name) {
                Some(current) if values.iter().any(|v| if any_case { v.eq_ignore_ascii_case(current) } else { v == current }) => current.to_owned(),
                _ => values.join(","),
            },
            _ => return,
        };
        self.set_option(qualifier, name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{cond, source, stream};

    #[test]
    fn an_option_set_for_a_codec_is_read_back_for_it() {
        let mut plan = Plan::default();
        plan.set_option(Some("h264"), "level", "41".into());
        assert_eq!(plan.option(Some("h264"), "level"), Some("41"));
    }

    #[test]
    fn an_option_set_twice_keeps_one_entry_with_the_latest_value() {
        let mut plan = Plan::default();
        plan.set_option(None, "maxwidth", "1280".into());
        plan.set_option(None, "maxwidth", "960".into());
        assert_eq!(plan.options.len(), 1);
        assert_eq!(plan.option(None, "maxwidth"), Some("960"));
    }

    #[test]
    fn an_empty_option_reads_as_unset() {
        let mut plan = Plan::default();
        plan.set_option(None, "profile", String::new());
        assert_eq!(plan.option(None, "profile"), None);
    }

    #[test]
    fn a_request_for_more_channels_than_the_global_limit_gets_the_limit() {
        let mut plan = Plan { global_max_audio_channels: Some(2), ..Plan::default() };
        plan.set_option(Some("aac"), "audiochannels", "6".into());
        assert_eq!(plan.target_audio_channels(Some("aac")), Some(2));
    }

    #[test]
    fn without_any_limit_there_is_no_channel_count() {
        assert_eq!(Plan::default().target_audio_channels(Some("aac")), None);
    }

    #[test]
    fn a_height_condition_sets_the_largest_height() {
        let mut plan = Plan::default();
        plan.apply_conditions(&[ProfileCondition { condition: "LessThanEqual".into(), property: "Height".into(), value: Some("1080".into()), is_required: false }], None);
        assert_eq!(plan.max_height, Some(1080));
    }

    #[test]
    fn a_greater_than_condition_sets_nothing() {
        let mut plan = Plan::default();
        plan.apply_conditions(&[cond("Height", "GreaterThanEqual", "720")], None);
        assert_eq!(plan.max_height, None);
    }

    #[test]
    fn a_transcode_keeps_the_codecs_of_the_source_track_when_the_profile_lists_it() {
        let mut track = stream("Audio", None, false, "Unknown");
        track.codec = Some("ac3".into());
        track.is_default = true;
        let plan = Plan { audio_codecs: vec!["aac".into(), "ac3".into()], ..Plan::default() };
        assert_eq!(plan.target_audio_codecs(&source(vec![track])), ["ac3"]);
    }

    #[test]
    fn a_transcode_of_a_file_without_audio_keeps_every_listed_codec() {
        let plan = Plan { audio_codecs: vec!["aac".into(), "ac3".into()], ..Plan::default() };
        assert_eq!(plan.target_audio_codecs(&source(Vec::new())), ["aac", "ac3"]);
    }
}
