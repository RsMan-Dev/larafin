//! Jellyfin's stream decision for a video: direct play, direct stream or transcode against the client's
//! `DeviceProfile`, the subtitle delivery, and the `TranscodingUrl` the client will open.

use std::fmt::Write;

/// Bytes a query value cannot hold as is.
const QUERY_VALUE: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'&').add(b'+').add(b'/').add(b'=').add(b'?');

use crate::jellyfin::device_profile::{self as dp, CodecProfile, DeviceProfile, DirectPlayProfile, ProfileCondition, SubtitleProfile, TranscodingProfile};
use larafin_media_source::{MediaSourceJson, MediaStreamJson};

const HLS_VIDEO: [&str; 4] = ["h264", "hevc", "vp9", "av1"];
pub(crate) const HLS_AUDIO_TS: [&str; 4] = ["aac", "ac3", "eac3", "mp3"];
pub(crate) const HLS_AUDIO_MP4: [&str; 9] = ["aac", "ac3", "eac3", "mp3", "alac", "flac", "opus", "dts", "truehd"];
const RANGE_TYPES: [&str; 13] = [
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

fn key(qualifier: Option<&str>, name: &str) -> String {
    match qualifier.filter(|q| !q.is_empty()) {
        Some(q) => format!("{q}-{name}"),
        None => name.to_owned(),
    }
}

fn eq(a: Option<&str>, b: Option<&str>) -> bool {
    a.unwrap_or_default().eq_ignore_ascii_case(b.unwrap_or_default())
}

/// Jellyfin's `Math.Min`/plain set for a numeric condition; it has no way to express `GreaterThanEqual`.
fn bounded<T: PartialOrd + Copy>(op: &str, n: T, current: Option<T>) -> Option<T> {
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

    /// Jellyfin's `StreamInfo.ToUrl`: the same parameters, in the same order.
    pub fn url(&self, source: &MediaSourceJson, item_id: &str, device_id: &str, play_session_id: &str, token: &str) -> String {
        let hls = eq(self.protocol.as_deref(), Some("hls"));
        let container = self.container.as_deref().filter(|c| !c.is_empty());
        let mut u = format!("/videos/{item_id}");
        match (hls, container) {
            (true, _) => u.push_str("/master.m3u8?"),
            (false, Some(c)) => _ = write!(u, "/stream.{c}?"),
            (false, None) => u.push_str("/stream?"),
        }
        let direct = self.is_direct_stream();
        // Values are encoded: a base64 DeviceId holds `+`, `/` and `=`; commas of codec lists stay readable.
        let mut add = |k: &str, v: &dyn std::fmt::Display| _ = write!(u, "&{k}={}", percent_encoding::utf8_percent_encode(&v.to_string(), QUERY_VALUE));
        if !device_id.is_empty() {
            add("DeviceId", &device_id);
        }
        add("MediaSourceId", &source.id);
        if direct {
            add("Static", &"true");
        }
        if !self.video_codecs.is_empty() {
            add("VideoCodec", &self.video_codecs.join(","));
        }
        if !self.audio_codecs.is_empty() {
            add("AudioCodec", &self.audio_codecs.join(","));
        }
        if let Some(i) = self.audio_stream_index {
            add("AudioStreamIndex", &i);
        }
        if let Some(i) = self.subtitle_stream_index.filter(|&i| i != -1 && (self.always_burn || self.subtitle_method != "External")) {
            add("SubtitleStreamIndex", &i);
        }
        let numbers = [("VideoBitrate", self.video_bitrate), ("AudioBitrate", self.audio_bitrate), ("AudioSampleRate", self.audio_sample_rate)];
        for (k, v) in numbers.iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
            add(k, &v);
        }
        if let Some(f) = self.max_framerate {
            add("MaxFramerate", &f);
        }
        for (k, v) in [("MaxWidth", self.max_width), ("MaxHeight", self.max_height)].iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
            add(k, &v);
        }
        if hls {
            if let Some(c) = container {
                add("SegmentContainer", &c);
            }
            for (k, v) in [("SegmentLength", self.segment_length), ("MinSegments", self.min_segments)].iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
                add(k, &v);
            }
        }
        add("PlaySessionId", &play_session_id);
        if !token.is_empty() {
            add("ApiKey", &token);
        }
        if !direct {
            let flags = [("RequireNonAnamorphic", self.require_non_anamorphic)];
            for (k, _) in flags.iter().filter(|(_, b)| *b) {
                add(k, &"True");
            }
            if let Some(c) = self.transcoding_max_audio_channels {
                add("TranscodingMaxAudioChannels", &c);
            }
            let flags = [("EnableSubtitlesInManifest", self.enable_subtitles_in_manifest), ("EnableMpegtsM2TsMode", self.enable_mpegts_m2ts_mode), ("EstimateContentLength", self.estimate_content_length)];
            for (k, _) in flags.iter().filter(|(_, b)| *b) {
                add(k, &"True");
            }
            if let Some(seek) = self.transcode_seek_info.as_deref().filter(|s| !s.eq_ignore_ascii_case("Auto")) {
                add("TranscodeSeekInfo", &seek);
            }
            if self.copy_timestamps {
                add("CopyTimestamps", &"True");
            }
            add("RequireAvc", &self.require_avc);
            add("EnableAudioVbrEncoding", &self.enable_audio_vbr_encoding);
        }
        if !source.e_tag.is_empty() {
            add("Tag", &source.e_tag);
        }
        if self.subtitle_stream_index.is_some() && self.subtitle_method != "External" {
            add("SubtitleMethod", &self.subtitle_method);
            if self.subtitle_method == "Embed" && !self.subtitle_codecs.is_empty() {
                add("SubtitleCodec", &self.subtitle_codecs.join(","));
            }
        }
        for (k, v) in &self.options {
            add(k, &v.replace(' ', ""));
        }
        if !direct && self.reasons != 0 {
            add("TranscodeReasons", &dp::reason_names(self.reasons).join(","));
        }
        // 12.4 turns the first `&` after the path into `?`.
        u.replacen("?&", "?", 1)
    }
}

fn stream<'s>(source: &'s MediaSourceJson, kind: &str, index: i64) -> Option<&'s MediaStreamJson> {
    source.media_streams.iter().find(|s| s.kind == kind && s.index == Some(index))
}

/// Jellyfin's `GetDefaultAudioStream`: the asked track, else the default one, else the first.
fn default_audio(source: &MediaSourceJson, index: Option<i64>) -> Option<&MediaStreamJson> {
    let audio = || source.media_streams.iter().filter(|s| s.kind == "Audio");
    index.filter(|&i| i != -1).and_then(|i| audio().find(|s| s.index == Some(i))).or_else(|| audio().find(|s| s.is_default)).or_else(|| audio().next())
}

fn is_secondary(source: &MediaSourceJson, audio: &MediaStreamJson) -> Option<bool> {
    if audio.is_external {
        return Some(false);
    }
    source.media_streams.iter().find(|s| s.kind == "Audio" && !s.is_external).map(|s| s.index != audio.index)
}

/// The audio tracks direct play may switch to when the client did not pin one.
fn candidates(source: &MediaSourceJson, audio: Option<&MediaStreamJson>, c: &Choice) -> Vec<MediaStreamJson> {
    let all = || source.media_streams.iter().filter(|s| s.kind == "Audio");
    let Some(audio) = audio else { return Vec::new() };
    if c.audio_stream_index.is_some_and(|i| i >= 0) {
        return vec![audio.clone()];
    }
    let defaults = |streams: Vec<&MediaStreamJson>| streams.into_iter().filter(|s| s.is_default).cloned().collect::<Vec<_>>();
    if c.by_language {
        let same = all().filter(|s| s.language == audio.language).collect::<Vec<_>>();
        if !c.by_default {
            return same.into_iter().cloned().collect();
        }
        let preferred = defaults(same);
        return if preferred.is_empty() { defaults(all().collect()) } else { preferred };
    }
    match (c.by_default, audio.is_default) {
        (true, _) | (false, true) => defaults(all().collect()),
        (false, false) => all().cloned().collect(),
    }
}

/// Jellyfin's `NormalizeMediaSourceFormatIntoSingleContainer`: `mov,mp4,m4a` becomes the one the client plays.
fn single_container(container: Option<&str>, profile: &DeviceProfile, chosen: Option<&DirectPlayProfile>) -> Option<String> {
    let input = container?;
    if !input.contains(',') {
        return Some(input.to_owned());
    }
    let profiles = chosen.map_or(profile.direct_play_profiles.iter().flatten().collect::<Vec<_>>(), |p| vec![p]);
    let found = larafin_media_source::csv(input).into_iter().find(|f| profiles.iter().any(|p| p.kind.eq_ignore_ascii_case("Video") && p.supports_container(Some(f))));
    Some(found.unwrap_or_else(|| input.to_owned()))
}

/// Jellyfin's `GetDefaultSubtitleStreamIndex`: among equally scored tracks, the first an External profile sends as is.
// shortcut: VobSub as .mks is not served, so its profile case is left out; add it with that delivery.
fn default_subtitle(source: &MediaSourceJson, profiles: &[SubtitleProfile]) -> Option<i64> {
    let subs = || source.media_streams.iter().filter(|s| s.kind == "Subtitle" && s.score.is_some());
    let top = subs().filter_map(|s| s.score).max();
    let tied: Vec<&MediaStreamJson> = subs().filter(|s| s.score == top).collect();
    let external = |s: &MediaStreamJson| profiles.iter().any(|p| p.method.eq_ignore_ascii_case("External") && eq(p.format.as_deref(), s.codec.as_deref()));
    tied.iter().find(|s| tied.len() > 1 && external(s)).and_then(|s| s.index).or(source.default_subtitle_stream_index)
}

/// Jellyfin's `BuildVideoItem`. Changes the source as Jellyfin does: its container, transcoding fields,
/// and the channels of a track down-mixed for the client.
pub fn decide(source: &mut MediaSourceJson, c: &Choice) -> Plan {
    let p = c.profile;
    let mut plan = Plan {
        subtitle_stream_index: c.subtitle_stream_index.or_else(|| default_subtitle(source, &p.subtitle_profiles)),
        always_burn: c.always_burn,
        subtitle_method: "Encode".to_owned(),
        ..Plan::default()
    };
    let subtitle = plan.subtitle_stream_index.and_then(|i| stream(source, "Subtitle", i)).cloned();
    let audio = default_audio(source, c.audio_stream_index.or(Some(source.default_audio_stream_index))).cloned();
    plan.audio_stream_index = audio.as_ref().and_then(|a| a.index);
    let candidates = candidates(source, audio.as_ref(), c);
    let video = source.media_streams.iter().find(|s| s.kind == "Video").cloned();
    let max = c.max_bitrate.filter(|&m| m > 0).unwrap_or(i64::from(i32::MAX));
    let exceeded = source.bitrate.unwrap_or(40_000_000) > max;
    let (dp_ok, ds_ok) = (c.enable_direct_play && !exceeded, c.enable_direct_stream && !exceeded);
    let mut reasons = if exceeded { dp::CONTAINER_BITRATE_EXCEEDS_LIMIT } else { 0 };
    let mut chosen = None;
    if dp_ok || ds_ok {
        let (profile, method, audio_index, why) = direct_play_profile(c, source, video.as_ref(), &candidates, subtitle.as_ref(), dp_ok, ds_ok);
        reasons |= why;
        if let Some(method) = method {
            chosen = profile;
            plan.method = method;
            plan.container = single_container(source.container.as_deref(), p, chosen);
            plan.video_codecs = video.iter().filter_map(|v| v.codec.clone()).collect();
            let audio_index = audio_index.or(audio.as_ref().and_then(|a| a.index));
            if method == Method::DirectPlay {
                plan.protocol = Some("http".to_owned());
                if let Some(i) = audio_index {
                    plan.audio_stream_index = Some(i);
                    plan.audio_codecs = stream(source, "Audio", i).and_then(|s| s.codec.clone()).into_iter().collect();
                }
            } else {
                plan.audio_stream_index = audio.as_ref().and_then(|a| a.index);
                plan.audio_codecs = larafin_media_source::csv(chosen.and_then(|d| d.audio_codec.as_deref()).unwrap_or_default());
                source.transcoding_container = plan.container.clone();
                source.transcoding_sub_protocol = "http".to_owned();
                plan.protocol = Some("http".to_owned());
                let (container, vc, ac) = chosen.map_or((None, None, None), |d| (d.container.as_deref(), d.video_codec.as_deref(), d.audio_codec.as_deref()));
                build_stream(&mut plan, c, source, video.as_ref(), audio.clone(), &candidates, container, vc, ac);
            }
            if let Some(s) = &subtitle {
                let sp = subtitle_profile(source, s, &p.subtitle_profiles, method, chosen.and_then(|d| d.container.as_deref()), None);
                plan.subtitle_method = sp.method;
                plan.subtitle_format = sp.format;
            }
        }
    }
    plan.reasons = reasons;
    if plan.method == Method::Transcode
        && let Some(t) = transcode_profile(c, source, video.as_ref(), audio.as_ref()) {
            from_transcoding_profile(source, &mut plan, t);
            let container = t.container.as_deref();
            build_stream(&mut plan, c, source, video.as_ref(), audio.clone(), &candidates, container, t.video_codec.as_deref(), t.audio_codec.as_deref());
            if let Some(s) = &subtitle {
                let sp = subtitle_profile(source, s, &p.subtitle_profiles, Method::Transcode, container, t.protocol.as_deref());
                plan.subtitle_codecs = vec![sp.format.clone().unwrap_or_default()];
                plan.subtitle_method = sp.method;
                plan.subtitle_format = sp.format;
            }
            if plan.reasons & (dp::VIDEO_REASONS | dp::CONTAINER_BITRATE_EXCEEDS_LIMIT) != 0 {
                plan.apply_conditions(&t.conditions, None);
            }
        }
    source.container = single_container(source.container.as_deref(), p, chosen);
    plan
}

/// Jellyfin's `GetVideoDirectPlayProfile`: the best direct play profile, or why none fits.
fn direct_play_profile<'p>(
    c: &Choice<'p>, source: &MediaSourceJson, video: Option<&MediaStreamJson>, candidates: &[MediaStreamJson], subtitle: Option<&MediaStreamJson>,
    dp_ok: bool, ds_ok: bool,
) -> (Option<&'p DirectPlayProfile>, Option<Method>, Option<i64>, u32) {
    let p = c.profile;
    let container = source.container.as_deref();
    let container_reasons = dp::container_failures(p, container, video, source);
    let video_reasons = video.map_or(0, |v| dp::video_codec_failures(p, container, v, source));
    let audio_reasons = |a: &MediaStreamJson| {
        let external = if a.is_external { dp::AUDIO_IS_EXTERNAL } else { 0 };
        dp::video_audio_failures(p, container, a.codec.as_deref(), a, Some(is_secondary(source, a).unwrap_or(false))) | external
    };
    let subtitle_reasons = subtitle.map_or(0, |s| {
        let method = subtitle_profile(source, s, &p.subtitle_profiles, Method::DirectPlay, container, None).method;
        if ["Drop", "External", "Embed"].iter().any(|m| m.eq_ignore_ascii_case(&method)) { 0 } else { dp::SUBTITLE_CODEC_NOT_SUPPORTED }
    });
    let rankings = [dp::VIDEO_CODEC_NOT_SUPPORTED, dp::VIDEO_CODEC_REASONS, dp::AUDIO_CODEC_NOT_SUPPORTED, dp::AUDIO_CODEC_REASONS, dp::CONTAINER_REASONS];
    let mut container_supported = false;
    let mut analyzed = p.direct_play_profiles.iter().flatten().filter(|d| d.kind.eq_ignore_ascii_case("Video")).enumerate().map(|(order, d)| {
        let mut why = 0;
        if d.supports_container(container) {
            container_supported = true;
        } else {
            why |= dp::CONTAINER_NOT_SUPPORTED;
        }
        if !d.supports_video_codec(video.and_then(|v| v.codec.as_deref())) {
            why |= dp::VIDEO_CODEC_NOT_SUPPORTED;
        }
        let selected = candidates.iter().find(|a| d.supports_audio_codec(a.codec.as_deref()));
        if selected.is_none() && !candidates.is_empty() {
            why |= dp::AUDIO_CODEC_NOT_SUPPORTED;
        }
        let mut failure = why | container_reasons | subtitle_reasons;
        if failure & dp::VIDEO_CODEC_NOT_SUPPORTED == 0 {
            failure |= video_reasons;
        }
        if failure & dp::AUDIO_CODEC_NOT_SUPPORTED == 0 {
            failure |= selected.map_or(0, audio_reasons);
        }
        let method = if failure == 0 && dp_ok && source.supports_direct_play {
            Some(Method::DirectPlay)
        } else if failure & !dp::DIRECT_STREAM_REASONS == 0 && ds_ok && source.supports_direct_stream {
            Some(Method::DirectStream)
        } else {
            None
        };
        let rank = rankings.iter().position(|&f| failure & f != 0).map_or(rankings.len() + 1, |i| i + 1);
        (d, method, selected.and_then(|a| a.index), failure, order, rank)
    }).collect::<Vec<_>>();
    analyzed.sort_by(|a, b| b.1.cmp(&a.1).then(b.5.cmp(&a.5)).then(a.4.cmp(&b.4)));
    if let Some(m) = analyzed.iter().find(|a| a.1.is_some()) {
        return (Some(m.0), m.1, m.2, m.3);
    }
    let why = analyzed.iter().find(|a| !container_supported || a.3 & dp::CONTAINER_NOT_SUPPORTED == 0).map_or(0, |a| a.3);
    (None, None, None, if why == 0 { dp::DIRECT_PLAY_ERROR } else { why })
}

/// Jellyfin's `GetVideoTranscodeProfile`: the first streaming profile that copies the most. An H.264 video, or one to encode, goes
/// in MPEG-TS when the client takes it: that stream alone goes from the copy to an encoding, and from a size to another, as the
/// link asks, without starting again. fMP4 is left for what MPEG-TS cannot carry to a browser: HEVC, AV1 and VP9 as they are.
fn transcode_profile<'p>(c: &Choice<'p>, source: &MediaSourceJson, video: Option<&MediaStreamJson>, audio: Option<&MediaStreamJson>) -> Option<&'p TranscodingProfile> {
    if !(source.supports_transcoding || source.supports_direct_stream) {
        return None;
    }
    let p = c.profile;
    let streaming = |t: &&TranscodingProfile| {
        t.kind.eq_ignore_ascii_case("Video")
            && t.context.as_deref().is_none_or(|x| x.eq_ignore_ascii_case("Streaming"))
            && audio.is_none_or(|a| t.apply_conditions.iter().all(|c| dp::video_audio_condition_ok(c, a, Some(false))))
    };
    p.transcoding_profiles.iter().filter(streaming).min_by_key(|t| {
        let container = t.container.as_deref();
        let mut rank = (3, true, 3);
        let over = c.max_bitrate.zip(source.bitrate).is_some_and(|(max, rate)| rate > max);
        let copied = video.filter(|v| c.allow_video_stream_copy && !over && dp::contains_container(t.video_codec.as_deref(), v.codec.as_deref()));
        if let Some(v) = copied {
            rank.0 = if dp::video_codec_failures(p, container, v, source) == 0 { 1 } else { 2 };
        }
        if video.is_some() && rank.0 > 1 {
            rank.0 = 2;
        }
        rank.1 = !(eq(container, Some("ts")) && eq(t.protocol.as_deref(), Some("hls")) && dp::contains_container(t.video_codec.as_deref(), Some("h264")));
        if let Some(a) = audio.filter(|_| c.allow_audio_stream_copy) {
            for codec in larafin_media_source::csv(t.audio_codec.as_deref().unwrap_or_default()).iter().map(String::as_str) {
                let same = eq(a.codec.as_deref(), Some(codec));
                let r = if dp::video_audio_failures(p, container, Some(codec), a, Some(false)) != 0 { 3 } else if same { 1 } else { 2 };
                rank.2 = rank.2.min(r);
                if rank.2 == 1 {
                    break;
                }
            }
        }
        rank
    })
}

/// Jellyfin's `SetStreamInfoOptionsFromTranscodingProfile`.
fn from_transcoding_profile(source: &mut MediaSourceJson, plan: &mut Plan, t: &TranscodingProfile) {
    source.transcoding_container = t.container.clone();
    source.transcoding_sub_protocol = t.protocol.clone().unwrap_or_else(|| "http".to_owned());
    plan.container = t.container.clone();
    plan.protocol = t.protocol.clone();
    plan.transcode_seek_info = t.transcode_seek_info.clone();
    plan.transcoding_max_audio_channels = t.max_audio_channels.as_deref().and_then(|c| c.trim().parse().ok());
    plan.estimate_content_length = t.estimate_content_length;
    plan.copy_timestamps = t.copy_timestamps;
    plan.enable_subtitles_in_manifest = t.enable_subtitles_in_manifest;
    plan.enable_mpegts_m2ts_mode = t.enable_mpegts_m2ts_mode;
    plan.enable_audio_vbr_encoding = t.enable_audio_vbr_encoding;
    plan.min_segments = t.min_segments.as_ref().and_then(|m| m.get()).filter(|&m| m > 0);
    plan.segment_length = Some(t.segment_length).filter(|&l| l > 0);
}

/// Jellyfin's `BuildStreamVideoItem`: codecs, codec options and bitrates for a direct stream or transcode.
#[allow(clippy::too_many_arguments)]
fn build_stream(
    plan: &mut Plan, c: &Choice, source: &mut MediaSourceJson, video: Option<&MediaStreamJson>, mut audio: Option<MediaStreamJson>,
    candidates: &[MediaStreamJson], container: Option<&str>, video_codec: Option<&str>, audio_codec: Option<&str>,
) {
    let p = c.profile;
    let hls = eq(plan.protocol.as_deref(), Some("hls"));
    let mut video_codecs = larafin_media_source::csv(video_codec.unwrap_or_default());
    if video_codecs.is_empty() {
        video_codecs.extend(video.and_then(|v| v.codec.clone()));
    }
    if hls {
        video_codecs.retain(|v| HLS_VIDEO.contains(&v.as_str()));
    }
    plan.video_codecs = video_codecs;
    plan.max_framerate = video.and_then(|v| v.reference_frame_rate).map(|f| f as f32);
    let q = video.and_then(|v| v.codec.as_deref());
    if let Some(v) = video {
        if let Some(level) = v.level {
            plan.set_option(q, "level", level.to_string());
        }
        if let Some(depth) = v.bit_depth {
            plan.set_option(q, "videobitdepth", depth.to_string());
        }
        if let Some(profile) = v.profile.as_deref().filter(|p| !p.is_empty()) {
            plan.set_option(q, "profile", profile.to_lowercase());
        }
    }
    let mut audio_codecs = larafin_media_source::csv(audio_codec.unwrap_or_default());
    if audio_codecs.is_empty() {
        audio_codecs.extend(audio.as_ref().and_then(|a| a.codec.clone()));
    }
    if hls {
        let allowed: &[&str] = if eq(plan.container.as_deref(), Some("mp4")) { &HLS_AUDIO_MP4 } else { &HLS_AUDIO_TS };
        audio_codecs.retain(|a| allowed.contains(&a.as_str()));
    }
    plan.audio_codecs = audio_codecs.clone();
    let supported = candidates.iter().find(|s| s.codec.as_deref().is_some_and(|x| audio_codecs.iter().any(|a| a.eq_ignore_ascii_case(x))));
    let exceeds = supported.is_some_and(|s| s.channels.is_some_and(|ch| ch > plan.transcoding_max_audio_channels.unwrap_or(i64::from(i32::MAX))));
    let direct_failures = supported.map_or(0, |s| dp::video_audio_failures(p, container, s.codec.as_deref(), s, Some(false)));
    plan.reasons |= direct_failures;
    if audio.is_some() && supported.is_none() {
        plan.reasons |= dp::AUDIO_CODEC_NOT_SUPPORTED;
    }
    let direct = supported.filter(|_| !exceeds && direct_failures == 0 && plan.reasons & dp::CONTAINER_BITRATE_EXCEEDS_LIMIT == 0).cloned();
    if exceeds {
        // Jellyfin writes the down-mix into the source's own track, which the client then reads.
        let target = default_audio(source, plan.audio_stream_index).and_then(|t| t.index);
        if let Some(track) = source.media_streams.iter_mut().find(|s| s.kind == "Audio" && target.is_some() && s.index == target) {
            plan.reasons |= dp::AUDIO_CHANNELS_NOT_SUPPORTED;
            track.channels = plan.transcoding_max_audio_channels;
            if let Some(a) = audio.as_mut().filter(|a| a.index == track.index) {
                a.channels = track.channels;
            }
        }
    }
    plan.audio_codecs = audio_codecs;
    if let Some(d) = direct {
        plan.audio_stream_index = d.index;
        plan.audio_codecs = d.codec.iter().cloned().collect();
        plan.audio_sample_rate = d.sample_rate;
        plan.set_option(q, "audiochannels", d.channels.map(|ch| ch.to_string()).unwrap_or_default());
        if let Some(profile) = d.profile.as_deref().filter(|p| !p.is_empty()) {
            plan.set_option(d.codec.as_deref(), "profile", profile.to_lowercase());
        }
        if let Some(level) = d.level.filter(|&l| l != 0.0) {
            plan.set_option(d.codec.as_deref(), "level", level.to_string());
        }
        audio = Some(d);
    }
    let use_sub = hls;
    let video_profiles = p.codec_profiles.iter().filter(|cp| {
        cp.kind.eq_ignore_ascii_case("Video")
            && cp.contains_any_codec(&plan.video_codecs, container, use_sub)
            && cp.apply_conditions.iter().all(|a| dp::video_condition_ok(a, video, source))
    });
    for cp in video_profiles.collect::<Vec<&CodecProfile>>().into_iter().rev() {
        for codec in plan.video_codecs.clone() {
            if cp.contains_codec(Some(&codec), container, use_sub) {
                plan.apply_conditions(&cp.conditions, Some(&codec));
            }
        }
    }
    let channels = if exceeds { plan.transcoding_max_audio_channels } else { c.max_audio_channels };
    plan.global_max_audio_channels = channels;
    // Sized to the max the device asked, not to our cap: `hls` compresses the track in its own format when the rate is low.
    let bitrate = audio_bitrate(c.asked_bitrate.unwrap_or(0), &plan.target_audio_codecs(source), audio.as_ref(), plan);
    plan.audio_bitrate = Some(plan.audio_bitrate.map_or(bitrate, |b| b.min(bitrate)));
    // shortcut: without an audio track Jellyfin still checks VideoAudio conditions against empty values; skipped here.
    if let Some(a) = &audio {
        let secondary = is_secondary(source, a);
        let audio_profiles = p.codec_profiles.iter().filter(|cp| {
            cp.kind.eq_ignore_ascii_case("VideoAudio")
                && cp.contains_any_codec(&plan.audio_codecs, container, false)
                && cp.apply_conditions.iter().all(|x| dp::video_audio_condition_ok(x, a, secondary))
        });
        for cp in audio_profiles.collect::<Vec<&CodecProfile>>().into_iter().rev() {
            if let Some(codec) = plan.audio_codecs.iter().find(|x| cp.contains_codec(Some(x), container, false)).cloned() {
                plan.apply_conditions(&cp.conditions, Some(&codec));
            }
        }
    }
    if let Some(max) = c.max_bitrate {
        let available = max - plan.audio_bitrate.unwrap_or(0);
        plan.video_bitrate = Some(available.min(plan.video_bitrate.unwrap_or(available)).max(64_000));
    }
}

fn default_audio_bitrate(codec: Option<&str>, channels: Option<i64>) -> i64 {
    let channels = channels.unwrap_or(0);
    let pick = |mono, stereo, surround| if channels < 2 { mono } else if channels >= 6 { surround } else { stereo };
    match codec.map(str::to_ascii_lowercase).as_deref() {
        Some("aac" | "mp3" | "ac3" | "eac3") => pick(128_000, 384_000, 640_000),
        Some("flac" | "alac") => pick(768_000, 1_536_000, 3_584_000),
        _ => 192_000,
    }
}

/// Jellyfin's `GetAudioBitrate`: what the audio may take out of the total bitrate.
fn audio_bitrate(max_total: i64, targets: &[String], audio: Option<&MediaStreamJson>, plan: &Plan) -> i64 {
    let target = targets.first().map(String::as_str);
    let channels = plan.target_audio_channels(target);
    let mut limit = i64::MAX;
    let mut bitrate = 192_000;
    if let Some(a) = audio {
        let other_codec = a.codec.as_deref().is_some_and(|x| !x.is_empty() && !targets.is_empty() && !targets.iter().any(|t| t.eq_ignore_ascii_case(x)));
        bitrate = match (channels, a.channels) {
            (Some(t), Some(ch)) if ch > t => default_audio_bitrate(target, Some(t)),
            (Some(_), Some(ch)) if other_codec => default_audio_bitrate(target, Some(ch)),
            _ => a.bit_rate.unwrap_or_else(|| default_audio_bitrate(target, channels)),
        };
        if a.channels == Some(1) && a.bit_rate.unwrap_or(0) < 64_000 {
            limit = 64_000;
        }
    }
    if max_total > 0 {
        let steps = [(640_000, 128_000), (2_000_000, 384_000), (3_000_000, 448_000), (4_000_000, 640_000), (5_000_000, 768_000), (10_000_000, 1_536_000), (15_000_000, 2_304_000), (20_000_000, 3_584_000)];
        bitrate = bitrate.min(steps.iter().find(|(total, _)| max_total <= *total).map_or(7_168_000, |(_, b)| *b));
    }
    bitrate.min(limit)
}

/// Jellyfin's `MediaStream.IsTextFormat`.
fn is_text_format(format: Option<&str>) -> bool {
    let f = format.unwrap_or_default().to_ascii_lowercase();
    f.contains("microdvd") || !(f.contains("pgs") || f.contains("dvdsub") || f.contains("dvbsub") || f == "sup" || f == "sub")
}

fn converts_to(s: &MediaStreamJson, to: Option<&str>) -> bool {
    let ass = |c: Option<&str>| c.is_some_and(|c| c.eq_ignore_ascii_case("ass") || c.eq_ignore_ascii_case("ssa"));
    s.is_text_subtitle_stream && !ass(s.codec.as_deref()) && !ass(to)
}

fn embed_supported(container: Option<&str>) -> bool {
    container.filter(|c| !c.is_empty()).is_some_and(|c| !dp::contains_container(Some(c), Some("ts,mpegts,mp4")) && dp::contains_container(Some(c), Some("mkv,matroska")))
}

/// Jellyfin's `GetSubtitleProfile`: how a subtitle track reaches the client for this play method.
pub fn subtitle_profile(
    source: &MediaSourceJson, s: &MediaStreamJson, profiles: &[SubtitleProfile], method: Method, container: Option<&str>, protocol: Option<&str>,
) -> SubtitleProfile {
    let language = s.language.as_deref();
    let is = |p: &SubtitleProfile, m: &str| p.method.eq_ignore_ascii_case(m);
    if !s.is_external && (method != Method::Transcode || !eq(protocol, Some("hls"))) {
        let embeds = || {
            profiles.iter().filter(|p| {
                p.supports_language(language) && is(p, "Embed") && dp::contains_container(p.container.as_deref(), container) && (method != Method::Transcode || embed_supported(container))
            })
        };
        let same = embeds().find(|p| s.is_text_subtitle_stream == is_text_format(p.format.as_deref()) && eq(p.format.as_deref(), s.codec.as_deref()));
        if let Some(p) = same.or_else(|| embeds().find(|p| converts_to(s, p.format.as_deref()))) {
            return p.clone();
        }
    }
    let external = |convert: bool| {
        profiles.iter().find(|p| {
            let hls = is(p, "Hls");
            if !(is(p, "External") || hls) || (hls && method != Method::Transcode) || !p.supports_language(language) {
                return false;
            }
            let fits = (is(p, "External") && s.is_text_subtitle_stream == is_text_format(p.format.as_deref())) || (hls && s.is_text_subtitle_stream);
            if !fits {
                return false;
            }
            eq(s.codec.as_deref(), p.format.as_deref())
                || (convert && !source.is_infinite_stream && s.supports_external_stream && converts_to(s, p.format.as_deref()))
        })
    };
    external(false).or_else(|| external(true)).cloned().unwrap_or_else(|| SubtitleProfile { method: "Encode".to_owned(), format: s.codec.clone(), ..SubtitleProfile::default() })
}
