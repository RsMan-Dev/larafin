//! Client device profile: what a device can direct play or transcode to, and why a stream fails it.
//! Mirrors Jellyfin's DlnaProfile matching and TranscodeReason flags.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use larafin_media_source::{MediaSourceJson, MediaStreamJson};

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct DeviceProfile {
    /// Jellyfin's default when the client leaves it out: 8 Mbit/s.
    #[serde(default = "eight_megabits")]
    pub max_streaming_bitrate: Option<i64>,
    pub direct_play_profiles: Option<Vec<DirectPlayProfile>>,
    pub transcoding_profiles: Vec<TranscodingProfile>,
    pub container_profiles: Vec<ContainerProfile>,
    pub codec_profiles: Vec<CodecProfile>,
    pub subtitle_profiles: Vec<SubtitleProfile>,
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct DirectPlayProfile {
    pub container: Option<String>,
    pub audio_codec: Option<String>,
    pub video_codec: Option<String>,
    #[serde(rename = "Type")]
    pub kind: String,
}

impl DirectPlayProfile {
    pub fn supports_container(&self, container: Option<&str>) -> bool {
        contains_container(self.container.as_deref(), container)
    }

    pub fn supports_video_codec(&self, codec: Option<&str>) -> bool {
        self.kind.eq_ignore_ascii_case("video") && contains_container(self.video_codec.as_deref(), codec)
    }

    /// Video profiles can restrict audio codecs too, so both kinds count.
    pub fn supports_audio_codec(&self, codec: Option<&str>) -> bool {
        (self.kind.eq_ignore_ascii_case("audio") || self.kind.eq_ignore_ascii_case("video"))
            && contains_container(self.audio_codec.as_deref(), codec)
    }
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct TranscodingProfile {
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub protocol: Option<String>,
    pub transcode_seek_info: Option<String>,
    pub context: Option<String>,
    pub max_audio_channels: Option<String>,
    #[serde(rename = "Type")]
    pub kind: String,
    pub estimate_content_length: bool,
    #[serde(rename = "EnableMpegtsM2TsMode")]
    pub enable_mpegts_m2ts_mode: bool,
    pub copy_timestamps: bool,
    pub enable_subtitles_in_manifest: bool,
    pub break_on_non_key_frames: bool,
    /// Jellyfin defaults this to true, so a missing key must not mean false.
    #[serde(default = "default_true")]
    pub enable_audio_vbr_encoding: bool,
    /// A string for jellyfin-web (`'2'`), a number for other clients.
    pub min_segments: Option<Count>,
    pub segment_length: i64,
    pub conditions: Vec<ProfileCondition>,
    /// The audio the profile is only for (jellyfin-web keeps FLAC and Opus to two channels).
    pub apply_conditions: Vec<ProfileCondition>,
}

/// A count a client sends as a string (jellyfin-web) or as a number (the SDKs).
#[derive(Clone, laravel::Newtype, schemars::JsonSchema)]
pub struct Count(String);

impl Count {
    pub fn get(&self) -> Option<i64> {
        self.0.trim().parse().ok()
    }
}

impl Serialize for Count {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Number(i64),
            Text(String),
        }
        Ok(Self(match Either::deserialize(d)? {
            Either::Number(n) => n.to_string(),
            Either::Text(t) => t,
        }))
    }
}

fn eight_megabits() -> Option<i64> {
    Some(8_000_000)
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct ContainerProfile {
    #[serde(rename = "Type")]
    pub kind: String,
    pub conditions: Vec<ProfileCondition>,
    pub container: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct CodecProfile {
    #[serde(rename = "Type")]
    pub kind: String,
    pub conditions: Vec<ProfileCondition>,
    pub apply_conditions: Vec<ProfileCondition>,
    pub codec: Option<String>,
    pub container: Option<String>,
    pub sub_container: Option<String>,
}

impl CodecProfile {
    pub fn contains_codec(&self, codec: Option<&str>, container: Option<&str>, use_sub: bool) -> bool {
        self.container_matches(container, use_sub) && contains_list(self.codec.as_deref(), false, codec)
    }

    pub fn contains_any_codec(&self, codecs: &[String], container: Option<&str>, use_sub: bool) -> bool {
        self.container_matches(container, use_sub)
            && codecs
                .iter()
                .any(|codec| contains_list(self.codec.as_deref(), false, Some(codec)))
    }

    fn container_matches(&self, container: Option<&str>, use_sub: bool) -> bool {
        let own = match self.container.as_deref() {
            Some(own) if use_sub && own.eq_ignore_ascii_case("hls") => self.sub_container.as_deref(),
            own => own,
        };
        contains_container(own, container)
    }
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct ProfileCondition {
    pub condition: String,
    pub property: String,
    pub value: Option<String>,
    pub is_required: bool,
}

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct SubtitleProfile {
    pub format: Option<String>,
    pub method: String,
    pub language: Option<String>,
    pub container: Option<String>,
}

impl SubtitleProfile {
    pub fn supports_language(&self, language: Option<&str>) -> bool {
        match self.language.as_deref().filter(|l| !l.is_empty()) {
            None => true,
            Some(profile) => {
                contains_container(Some(profile), Some(language.filter(|l| !l.is_empty()).unwrap_or("und")))
            }
        }
    }
}

/// Jellyfin's ContainerHelper: a leading `-` turns the list into a blocklist.
pub fn contains_container(profile: Option<&str>, input: Option<&str>) -> bool {
    match profile {
        Some(list) if list.starts_with('-') => contains_list(Some(&list[1..]), true, input),
        _ => contains_list(profile, false, input),
    }
}

fn contains_list(list: Option<&str>, negative: bool, input: Option<&str>) -> bool {
    let Some(input) = input.filter(|s| !s.is_empty()) else {
        return negative;
    };
    let Some(list) = list.filter(|s| !s.is_empty()) else {
        return true;
    };
    let list = larafin_media_source::csv(list);
    let found = larafin_media_source::csv(input)
        .iter()
        .any(|i| list.iter().any(|p| p.eq_ignore_ascii_case(i)));
    found != negative
}

pub const CONTAINER_NOT_SUPPORTED: u32 = 1 << 0;
pub const VIDEO_CODEC_NOT_SUPPORTED: u32 = 1 << 1;
pub const AUDIO_CODEC_NOT_SUPPORTED: u32 = 1 << 2;
pub const SUBTITLE_CODEC_NOT_SUPPORTED: u32 = 1 << 3;
pub const AUDIO_IS_EXTERNAL: u32 = 1 << 4;
pub const SECONDARY_AUDIO_NOT_SUPPORTED: u32 = 1 << 5;
pub const VIDEO_PROFILE_NOT_SUPPORTED: u32 = 1 << 6;
pub const VIDEO_LEVEL_NOT_SUPPORTED: u32 = 1 << 7;
pub const VIDEO_RESOLUTION_NOT_SUPPORTED: u32 = 1 << 8;
pub const VIDEO_BIT_DEPTH_NOT_SUPPORTED: u32 = 1 << 9;
pub const VIDEO_FRAMERATE_NOT_SUPPORTED: u32 = 1 << 10;
pub const REF_FRAMES_NOT_SUPPORTED: u32 = 1 << 11;
pub const ANAMORPHIC_VIDEO_NOT_SUPPORTED: u32 = 1 << 12;
pub const INTERLACED_VIDEO_NOT_SUPPORTED: u32 = 1 << 13;
pub const AUDIO_CHANNELS_NOT_SUPPORTED: u32 = 1 << 14;
pub const AUDIO_PROFILE_NOT_SUPPORTED: u32 = 1 << 15;
pub const AUDIO_SAMPLE_RATE_NOT_SUPPORTED: u32 = 1 << 16;
pub const AUDIO_BIT_DEPTH_NOT_SUPPORTED: u32 = 1 << 17;
pub const CONTAINER_BITRATE_EXCEEDS_LIMIT: u32 = 1 << 18;
pub const VIDEO_BITRATE_NOT_SUPPORTED: u32 = 1 << 19;
pub const AUDIO_BITRATE_NOT_SUPPORTED: u32 = 1 << 20;
pub const UNKNOWN_VIDEO_STREAM_INFO: u32 = 1 << 21;
pub const UNKNOWN_AUDIO_STREAM_INFO: u32 = 1 << 22;
pub const DIRECT_PLAY_ERROR: u32 = 1 << 23;
pub const VIDEO_RANGE_TYPE_NOT_SUPPORTED: u32 = 1 << 24;
pub const VIDEO_CODEC_TAG_NOT_SUPPORTED: u32 = 1 << 25;
pub const STREAM_COUNT_EXCEEDS_LIMIT: u32 = 1 << 26;

pub const CONTAINER_REASONS: u32 = CONTAINER_NOT_SUPPORTED | CONTAINER_BITRATE_EXCEEDS_LIMIT;
pub const AUDIO_CODEC_REASONS: u32 = AUDIO_BITRATE_NOT_SUPPORTED
    | AUDIO_CHANNELS_NOT_SUPPORTED
    | AUDIO_PROFILE_NOT_SUPPORTED
    | AUDIO_SAMPLE_RATE_NOT_SUPPORTED
    | SECONDARY_AUDIO_NOT_SUPPORTED
    | AUDIO_BIT_DEPTH_NOT_SUPPORTED
    | AUDIO_IS_EXTERNAL;
pub const AUDIO_REASONS: u32 = AUDIO_CODEC_NOT_SUPPORTED | AUDIO_CODEC_REASONS;
pub const VIDEO_CODEC_REASONS: u32 = VIDEO_RESOLUTION_NOT_SUPPORTED
    | ANAMORPHIC_VIDEO_NOT_SUPPORTED
    | INTERLACED_VIDEO_NOT_SUPPORTED
    | VIDEO_BIT_DEPTH_NOT_SUPPORTED
    | VIDEO_BITRATE_NOT_SUPPORTED
    | VIDEO_FRAMERATE_NOT_SUPPORTED
    | VIDEO_LEVEL_NOT_SUPPORTED
    | REF_FRAMES_NOT_SUPPORTED
    | VIDEO_RANGE_TYPE_NOT_SUPPORTED
    | VIDEO_PROFILE_NOT_SUPPORTED;
pub const VIDEO_REASONS: u32 = VIDEO_CODEC_NOT_SUPPORTED | VIDEO_CODEC_REASONS;
pub const DIRECT_STREAM_REASONS: u32 = AUDIO_REASONS | CONTAINER_NOT_SUPPORTED | VIDEO_CODEC_TAG_NOT_SUPPORTED;

const REASON_NAMES: [(u32, &str); 27] = [
    (CONTAINER_NOT_SUPPORTED, "ContainerNotSupported"),
    (VIDEO_CODEC_NOT_SUPPORTED, "VideoCodecNotSupported"),
    (AUDIO_CODEC_NOT_SUPPORTED, "AudioCodecNotSupported"),
    (SUBTITLE_CODEC_NOT_SUPPORTED, "SubtitleCodecNotSupported"),
    (AUDIO_IS_EXTERNAL, "AudioIsExternal"),
    (SECONDARY_AUDIO_NOT_SUPPORTED, "SecondaryAudioNotSupported"),
    (VIDEO_PROFILE_NOT_SUPPORTED, "VideoProfileNotSupported"),
    (VIDEO_LEVEL_NOT_SUPPORTED, "VideoLevelNotSupported"),
    (VIDEO_RESOLUTION_NOT_SUPPORTED, "VideoResolutionNotSupported"),
    (VIDEO_BIT_DEPTH_NOT_SUPPORTED, "VideoBitDepthNotSupported"),
    (VIDEO_FRAMERATE_NOT_SUPPORTED, "VideoFramerateNotSupported"),
    (REF_FRAMES_NOT_SUPPORTED, "RefFramesNotSupported"),
    (ANAMORPHIC_VIDEO_NOT_SUPPORTED, "AnamorphicVideoNotSupported"),
    (INTERLACED_VIDEO_NOT_SUPPORTED, "InterlacedVideoNotSupported"),
    (AUDIO_CHANNELS_NOT_SUPPORTED, "AudioChannelsNotSupported"),
    (AUDIO_PROFILE_NOT_SUPPORTED, "AudioProfileNotSupported"),
    (AUDIO_SAMPLE_RATE_NOT_SUPPORTED, "AudioSampleRateNotSupported"),
    (AUDIO_BIT_DEPTH_NOT_SUPPORTED, "AudioBitDepthNotSupported"),
    (CONTAINER_BITRATE_EXCEEDS_LIMIT, "ContainerBitrateExceedsLimit"),
    (VIDEO_BITRATE_NOT_SUPPORTED, "VideoBitrateNotSupported"),
    (AUDIO_BITRATE_NOT_SUPPORTED, "AudioBitrateNotSupported"),
    (UNKNOWN_VIDEO_STREAM_INFO, "UnknownVideoStreamInfo"),
    (UNKNOWN_AUDIO_STREAM_INFO, "UnknownAudioStreamInfo"),
    (DIRECT_PLAY_ERROR, "DirectPlayError"),
    (VIDEO_RANGE_TYPE_NOT_SUPPORTED, "VideoRangeTypeNotSupported"),
    (VIDEO_CODEC_TAG_NOT_SUPPORTED, "VideoCodecTagNotSupported"),
    (STREAM_COUNT_EXCEEDS_LIMIT, "StreamCountExceedsLimit"),
];

/// The video codecs `capabilities` describes.
const LOGGED_CODECS: [&str; 4] = ["h264", "hevc", "av1", "vp9"];

/// Whether the codec profile is a video one naming `codec` (its codec list is comma separated).
fn video_codec_profile(profile: &CodecProfile, codec: &str) -> bool {
    profile.kind.eq_ignore_ascii_case("video") && profile.codec.as_deref().is_some_and(|list| list.split(',').any(|c| c.trim().eq_ignore_ascii_case(codec)))
}

/// Whether the profile direct plays `codec` in the video profile `video_profile` (`high`, `main 10`…) and the range
/// `range` (`SDR`, `HDR10`…): a direct play profile names the codec, and each required `EqualsAny` condition of its
/// codec profiles admits the values. A condition the profile does not state admits anything.
pub fn supports(profile: &DeviceProfile, codec: &str, video_profile: &str, range: &str) -> bool {
    let direct = profile.direct_play_profiles.as_ref().is_some_and(|dp| dp.iter().any(|d| d.supports_video_codec(Some(codec))));
    let allowed = profile.codec_profiles.iter().filter(|p| video_codec_profile(p, codec)).all(|p| {
        p.conditions.iter().filter(|c| c.is_required && c.condition.eq_ignore_ascii_case("EqualsAny")).all(|c| {
            let wanted = match c.property.as_str() {
                "VideoProfile" => video_profile,
                "VideoRangeType" => range,
                _ => return true,
            };
            c.value.as_deref().is_some_and(|values| values.split('|').any(|v| v.trim().eq_ignore_ascii_case(wanted)))
        })
    });
    direct && allowed
}

/// One line of what the profile says of each video codec: the profiles and ranges its codec profiles allow, the largest
/// width, height and level, and whether a direct play profile names it. `-` where the profile says nothing.
pub fn capabilities(profile: &DeviceProfile) -> String {
    LOGGED_CODECS.iter().map(|codec| codec_capabilities(profile, codec)).collect::<Vec<_>>().join(" ")
}

fn codec_capabilities(profile: &DeviceProfile, codec: &str) -> String {
    let conditions: Vec<&ProfileCondition> = profile.codec_profiles.iter().filter(|p| video_codec_profile(p, codec)).flat_map(|p| p.conditions.iter()).collect();
    let values = |property: &str| {
        let found: Vec<&str> = conditions.iter().filter(|c| c.property.eq_ignore_ascii_case(property)).filter_map(|c| c.value.as_deref()).collect();
        if found.is_empty() { "-".to_owned() } else { found.join("|") }
    };
    // The largest the profile allows: its `LessThanEqual` limit.
    let limit = |property: &str| {
        conditions
            .iter()
            .find(|c| c.property.eq_ignore_ascii_case(property) && c.condition.eq_ignore_ascii_case("LessThanEqual"))
            .and_then(|c| c.value.as_deref()?.parse::<i64>().ok())
            .map_or_else(|| "-".to_owned(), |v| v.to_string())
    };
    let direct = profile.direct_play_profiles.as_ref().is_some_and(|dp| dp.iter().any(|d| d.supports_video_codec(Some(codec))));
    format!(
        "{codec}: profile={} range={} max={}x{} level<={} direct={direct}",
        values("VideoProfile"),
        values("VideoRangeType"),
        limit("Width"),
        limit("Height"),
        limit("VideoLevel"),
    )
}

/// Flag names in ascending bit order.
pub fn reason_names(reasons: u32) -> Vec<&'static str> {
    REASON_NAMES
        .iter()
        .filter(|(bit, _)| reasons & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// Jellyfin's GetTranscodeReasonForFailedCondition; properties without a reason yield 0.
pub fn reason_for(property: &str) -> u32 {
    match property.to_ascii_lowercase().as_str() {
        "audiobitrate" => AUDIO_BITRATE_NOT_SUPPORTED,
        "audiochannels" => AUDIO_CHANNELS_NOT_SUPPORTED,
        "audioprofile" => AUDIO_PROFILE_NOT_SUPPORTED,
        "audiosamplerate" => AUDIO_SAMPLE_RATE_NOT_SUPPORTED,
        "audiobitdepth" => AUDIO_BIT_DEPTH_NOT_SUPPORTED,
        "height" | "width" => VIDEO_RESOLUTION_NOT_SUPPORTED,
        "isanamorphic" => ANAMORPHIC_VIDEO_NOT_SUPPORTED,
        "isinterlaced" => INTERLACED_VIDEO_NOT_SUPPORTED,
        "issecondaryaudio" => SECONDARY_AUDIO_NOT_SUPPORTED,
        "numstreams" => STREAM_COUNT_EXCEEDS_LIMIT,
        "refframes" => REF_FRAMES_NOT_SUPPORTED,
        "videobitdepth" => VIDEO_BIT_DEPTH_NOT_SUPPORTED,
        "videobitrate" => VIDEO_BITRATE_NOT_SUPPORTED,
        "videocodectag" => VIDEO_CODEC_TAG_NOT_SUPPORTED,
        "videoframerate" => VIDEO_FRAMERATE_NOT_SUPPORTED,
        "videolevel" => VIDEO_LEVEL_NOT_SUPPORTED,
        "videoprofile" => VIDEO_PROFILE_NOT_SUPPORTED,
        "videorangetype" => VIDEO_RANGE_TYPE_NOT_SUPPORTED,
        _ => 0,
    }
}

const VIDEO_RANGE_TYPES: [&str; 13] = [
    "Unknown",
    "SDR",
    "HDR10",
    "HLG",
    "DOVI",
    "DOVIWithHDR10",
    "DOVIWithHLG",
    "DOVIWithSDR",
    "DOVIWithEL",
    "DOVIWithHDR10Plus",
    "DOVIWithELHDR10Plus",
    "DOVIInvalid",
    "HDR10Plus",
];

/// Numeric conditions; an unparsable value or unknown operator fails, as in Jellyfin.
fn num_ok<T: FromStr + PartialOrd + Copy>(c: &ProfileCondition, current: Option<T>) -> bool {
    let Some(current) = current else { return !c.is_required };
    let value = c.value.as_deref().unwrap_or_default();
    let op = c.condition.to_ascii_lowercase();
    if op == "equalsany" {
        return value
            .split('|')
            .any(|v| v.trim().parse::<T>().is_ok_and(|v| v == current));
    }
    let Ok(expected) = value.trim().parse::<T>() else {
        return false;
    };
    match op.as_str() {
        "equals" => current == expected,
        "notequals" => current != expected,
        "greaterthanequal" => current >= expected,
        "lessthanequal" => current <= expected,
        _ => false,
    }
}

fn str_ok(c: &ProfileCondition, current: Option<&str>) -> bool {
    let Some(current) = current.filter(|s| !s.is_empty()) else {
        return !c.is_required;
    };
    let value = c.value.as_deref().unwrap_or_default();
    match c.condition.to_ascii_lowercase().as_str() {
        "equalsany" => value.split('|').any(|v| v.eq_ignore_ascii_case(current)),
        "equals" => value.eq_ignore_ascii_case(current),
        "notequals" => !value.eq_ignore_ascii_case(current),
        _ => false,
    }
}

fn bool_ok(c: &ProfileCondition, current: Option<bool>) -> bool {
    let Some(current) = current else { return !c.is_required };
    let value = c.value.as_deref().unwrap_or_default().trim().to_ascii_lowercase();
    let Ok(expected) = value.parse::<bool>() else {
        return false;
    };
    match c.condition.to_ascii_lowercase().as_str() {
        "equals" => current == expected,
        "notequals" => current != expected,
        _ => false,
    }
}

/// `Unknown` is the absent value. HDR10Plus also satisfies any HDR10 condition.
fn range_ok(c: &ProfileCondition, current: Option<&str>) -> bool {
    let current = match current {
        Some(range) if !range.eq_ignore_ascii_case("Unknown") => range,
        _ => return !c.is_required,
    };
    if current.eq_ignore_ascii_case("HDR10Plus") && range_ok(c, Some("HDR10")) {
        return true;
    }
    let value = c.value.as_deref().unwrap_or_default();
    match c.condition.to_ascii_lowercase().as_str() {
        "equalsany" => value.split('|').any(|v| v.trim().eq_ignore_ascii_case(current)),
        op @ ("equals" | "notequals") => {
            let Some(expected) = VIDEO_RANGE_TYPES.iter().find(|r| r.eq_ignore_ascii_case(value.trim())) else {
                return false;
            };
            current.eq_ignore_ascii_case(expected) == (op == "equals")
        }
        _ => false,
    }
}

/// Jellyfin's IsVideoConditionSatisfied. Codec tag, packet length and timestamp are never known here.
pub fn video_condition_ok(c: &ProfileCondition, video: Option<&MediaStreamJson>, source: &MediaSourceJson) -> bool {
    let streams = &source.media_streams;
    let count = |kind: &str| streams.iter().filter(|s| s.kind.eq_ignore_ascii_case(kind)).count() as i64;
    match c.property.to_ascii_lowercase().as_str() {
        "isinterlaced" => bool_ok(c, video.map(|v| v.is_interlaced)),
        "isanamorphic" => bool_ok(c, video.and_then(|v| v.is_anamorphic)),
        "isavc" => bool_ok(c, video.and_then(|v| v.is_avc)),
        "videoframerate" => num_ok(c, Some(video.and_then(|v| v.reference_frame_rate).unwrap_or(0.0))),
        "videolevel" => num_ok(c, video.and_then(|v| v.level)),
        "videoprofile" => str_ok(c, video.and_then(|v| v.profile.as_deref())),
        "videorangetype" => range_ok(c, video.map(|v| v.video_range_type)),
        "videocodectag" | "packetlength" | "videotimestamp" => !c.is_required,
        "videobitdepth" => num_ok(c, video.and_then(|v| v.bit_depth)),
        "videobitrate" => num_ok(c, video.and_then(|v| v.bit_rate)),
        "height" => num_ok(c, video.and_then(|v| v.height)),
        "width" => num_ok(c, video.and_then(|v| v.width)),
        "refframes" => num_ok(c, video.and_then(|v| v.ref_frames)),
        "numstreams" => num_ok(c, Some(streams.len() as i64)),
        "numaudiostreams" => num_ok(c, Some(count("Audio"))),
        "numvideostreams" => num_ok(c, Some(count("Video"))),
        _ => true,
    }
}

/// Jellyfin's IsVideoAudioConditionSatisfied.
pub fn video_audio_condition_ok(c: &ProfileCondition, audio: &MediaStreamJson, is_secondary: Option<bool>) -> bool {
    match c.property.to_ascii_lowercase().as_str() {
        "audioprofile" => str_ok(c, audio.profile.as_deref()),
        "audiobitrate" => num_ok(c, audio.bit_rate),
        "audiochannels" => num_ok(c, audio.channels),
        "issecondaryaudio" => bool_ok(c, is_secondary),
        "audiosamplerate" => num_ok(c, audio.sample_rate),
        "audiobitdepth" => num_ok(c, audio.bit_depth),
        _ => false,
    }
}

fn video_failures(conditions: &[ProfileCondition], video: Option<&MediaStreamJson>, source: &MediaSourceJson) -> u32 {
    conditions
        .iter()
        .filter(|c| !video_condition_ok(c, video, source))
        .fold(0, |r, c| r | reason_for(&c.property))
}

/// Jellyfin's GetCompatibilityVideoCodec.
pub fn video_codec_failures(
    profile: &DeviceProfile,
    container: Option<&str>,
    video: &MediaStreamJson,
    source: &MediaSourceJson,
) -> u32 {
    profile
        .codec_profiles
        .iter()
        .filter(|p| {
            p.kind.eq_ignore_ascii_case("video")
                && p.contains_codec(video.codec.as_deref(), container, false)
                && p.apply_conditions
                    .iter()
                    .all(|c| video_condition_ok(c, Some(video), source))
        })
        .fold(0, |r, p| r | video_failures(&p.conditions, Some(video), source))
}

/// Jellyfin's GetCompatibilityContainer.
pub fn container_failures(
    profile: &DeviceProfile,
    container: Option<&str>,
    video: Option<&MediaStreamJson>,
    source: &MediaSourceJson,
) -> u32 {
    profile
        .container_profiles
        .iter()
        .filter(|p| p.kind.eq_ignore_ascii_case("video") && contains_container(p.container.as_deref(), container))
        .fold(0, |r, p| r | video_failures(&p.conditions, video, source))
}

/// Jellyfin's GetProfileConditionsForVideoAudio, reduced to the failing reasons.
pub fn video_audio_failures(
    profile: &DeviceProfile,
    container: Option<&str>,
    codec: Option<&str>,
    audio: &MediaStreamJson,
    is_secondary: Option<bool>,
) -> u32 {
    profile
        .codec_profiles
        .iter()
        .filter(|p| {
            p.kind.eq_ignore_ascii_case("videoaudio")
                && p.contains_codec(codec, container, false)
                && p.apply_conditions
                    .iter()
                    .all(|c| video_audio_condition_ok(c, audio, is_secondary))
        })
        .flat_map(|p| &p.conditions)
        .filter(|c| !video_audio_condition_ok(c, audio, is_secondary))
        .fold(0, |r, c| r | reason_for(&c.property))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_is_one_compact_line_per_video_codec() {
        let condition = |property: &str, condition: &str, value: &str| ProfileCondition {
            condition: condition.into(),
            property: property.into(),
            value: Some(value.into()),
            is_required: false,
        };
        let profile = DeviceProfile {
            direct_play_profiles: Some(vec![DirectPlayProfile { kind: "Video".into(), video_codec: Some("h264,hevc".into()), ..Default::default() }]),
            codec_profiles: vec![CodecProfile {
                kind: "Video".into(),
                codec: Some("h264".into()),
                conditions: vec![
                    condition("VideoProfile", "EqualsAny", "high|main"),
                    condition("VideoRangeType", "EqualsAny", "SDR"),
                    condition("Width", "LessThanEqual", "1920"),
                    condition("Height", "LessThanEqual", "1080"),
                    condition("VideoLevel", "LessThanEqual", "41"),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            capabilities(&profile),
            "h264: profile=high|main range=SDR max=1920x1080 level<=41 direct=true hevc: profile=- range=- max=-x- level<=- direct=true av1: profile=- range=- max=-x- level<=- direct=false vp9: profile=- range=- max=-x- level<=- direct=false"
        );
    }

    #[test]
    fn supports_admits_the_profiles_its_codec_profiles_state() {
        let required = |property: &str, value: &str| ProfileCondition {
            condition: "EqualsAny".into(),
            property: property.into(),
            value: Some(value.into()),
            is_required: true,
        };
        let profile = DeviceProfile {
            direct_play_profiles: Some(vec![DirectPlayProfile { kind: "Video".into(), video_codec: Some("h264".into()), ..Default::default() }]),
            codec_profiles: vec![CodecProfile {
                kind: "Video".into(),
                codec: Some("h264".into()),
                conditions: vec![required("VideoProfile", "high|main"), required("VideoRangeType", "SDR")],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(supports(&profile, "h264", "high", "SDR"));
        assert!(supports(&profile, "h264", "main", "SDR"));
        // High 10 and HDR are not in the profile's lists.
        assert!(!supports(&profile, "h264", "high 10", "SDR"));
        assert!(!supports(&profile, "h264", "high", "HDR10"));
        // Not direct played at all: no codec profile can help.
        assert!(!supports(&profile, "hevc", "main", "SDR"));
    }

    fn stream(kind: &str, level: Option<f64>, interlaced: bool, range: &'static str) -> MediaStreamJson {
        MediaStreamJson {
            index: None,
            kind: kind.into(),
            codec: Some("h264".into()),
            language: None,
            title: None,
            file_name: None,
            mime_type: None,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_hearing_impaired: false,
            uploaded: false,
            channels: None,
            channel_layout: None,
            bit_rate: None,
            bit_depth: None,
            sample_rate: None,
            width: None,
            height: None,
            average_frame_rate: None,
            real_frame_rate: None,
            profile: None,
            level,
            pixel_format: None,
            color_primaries: None,
            color_space: None,
            color_transfer: None,
            aspect_ratio: None,
            ref_frames: None,
            time_base: None,
            is_interlaced: interlaced,
            path: None,
            is_avc: Some(true),
            display_title: String::new(),
            is_text_subtitle_stream: false,
            supports_external_stream: false,
            video_range: "",
            video_range_type: range,
            audio_spatial_format: "",
            is_anamorphic: None,
            reference_frame_rate: None,
            localized_default: None,
            localized_external: None,
            localized_hearing_impaired: None,
            localized_forced: None,
            localized_undefined: None,
            is_original: false,
            localized_language: None,
            localized_original: None,
            delivery_method: None,
            delivery_url: None,
            is_external_url: None,
            codec_tag: None,
            dv_version_major: None,
            dv_version_minor: None,
            dv_profile: None,
            dv_level: None,
            rpu_present_flag: None,
            el_present_flag: None,
            bl_present_flag: None,
            dv_bl_signal_compatibility_id: None,
            hdr10_plus_present_flag: None,
            score: None,
        }
    }

    fn source(media_streams: Vec<MediaStreamJson>) -> MediaSourceJson {
        MediaSourceJson {
            protocol: "File",
            id: "1".into(),
            kind: "Default",
            container: Some("mkv".into()),
            size: None,
            name: String::new(),
            is_remote: false,
            path: None,
            run_time_ticks: None,
            supports_direct_play: true,
            supports_direct_stream: true,
            supports_transcoding: true,
            video_type: "VideoFile",
            transcoding_sub_protocol: "http".into(),
            bitrate: None,
            e_tag: String::new(),
            gen_pts_input: false,
            has_segments: false,
            ignore_dts: false,
            ignore_index: false,
            is_infinite_stream: false,
            read_at_native_framerate: false,
            requires_closing: false,
            requires_looping: false,
            requires_opening: false,
            supports_probing: false,
            use_most_compatible_transcoding_profile: false,
            default_audio_stream_index: 0,
            default_subtitle_stream_index: Some(-1),
            media_streams,
            media_attachments: vec![],
            required_http_headers: None,
            formats: None,
            transcoding_url: None,
            transcoding_container: None,
        }
    }

    fn cond(property: &str, op: &str, value: &str) -> ProfileCondition {
        ProfileCondition {
            condition: op.into(),
            property: property.into(),
            value: Some(value.into()),
            is_required: true,
        }
    }

    #[test]
    fn containers_and_reasons() {
        assert!(contains_container(Some("mkv,mp4"), Some("mov,mp4")));
        assert!(!contains_container(Some("-mkv"), Some("mkv")));
        assert!(contains_container(None, Some("x")));
        assert!(!contains_container(Some("mkv"), None));
        assert_eq!(
            reason_names(VIDEO_CODEC_NOT_SUPPORTED | AUDIO_CHANNELS_NOT_SUPPORTED),
            ["VideoCodecNotSupported", "AudioChannelsNotSupported"]
        );
    }

    #[test]
    fn min_segments_is_a_string_or_a_number() {
        for body in [r#"{"MinSegments":"2"}"#, r#"{"MinSegments":2}"#] {
            let p: TranscodingProfile = serde_json::from_str(body).unwrap();
            assert_eq!(p.min_segments.and_then(|m| m.get()), Some(2), "{body}");
        }
    }

    #[test]
    fn conditions() {
        let src = source(vec![stream("Video", Some(51.0), false, "SDR")]);
        let video = Some(&src.media_streams[0]);
        assert!(video_condition_ok(
            &cond("VideoLevel", "LessThanEqual", "52"),
            video,
            &src
        ));
        assert!(!video_condition_ok(
            &cond("VideoLevel", "LessThanEqual", "52"),
            Some(&stream("Video", Some(150.0), false, "SDR")),
            &src
        ));
        let hdr = stream("Video", None, false, "HDR10");
        assert!(video_condition_ok(
            &cond("VideoRangeType", "EqualsAny", "SDR|HDR10"),
            Some(&hdr),
            &src
        ));
        let interlaced = stream("Video", None, true, "SDR");
        assert!(!video_condition_ok(
            &cond("IsInterlaced", "NotEquals", "true"),
            Some(&interlaced),
            &src
        ));
    }

    #[test]
    fn deserializes_profile() {
        let json = r#"{"DirectPlayProfiles":[{"Type":"Video","Container":"mkv"}],"TranscodingProfiles":[{"Container":"ts","Type":"Video","Protocol":"hls","MaxAudioChannels":"2"}]}"#;
        let profile: DeviceProfile = serde_json::from_str(json).unwrap();
        assert_eq!(profile.direct_play_profiles.as_deref().unwrap()[0].kind, "Video");
        assert!(profile.direct_play_profiles.as_deref().unwrap()[0].supports_container(Some("mkv")));
        assert_eq!(profile.transcoding_profiles[0].max_audio_channels.as_deref(), Some("2"));
        assert!(profile.transcoding_profiles[0].enable_audio_vbr_encoding);
    }
}
