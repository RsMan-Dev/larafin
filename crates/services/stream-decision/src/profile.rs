//! The client's device profile: what its device can direct play or transcode to, as Jellyfin's `DeviceProfile` reads it.

use serde::{Deserialize, Serialize};

use crate::containers::{contains_container, contains_list};
use crate::subtitles::SubtitleProfile;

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
    pub(crate) fn get(&self) -> Option<i64> {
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

pub(crate) fn eight_megabits() -> Option<i64> {
    Some(8_000_000)
}

pub(crate) fn default_true() -> bool {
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
    pub(crate) fn contains_codec(&self, codec: Option<&str>, container: Option<&str>, use_sub: bool) -> bool {
        self.container_matches(container, use_sub) && contains_list(self.codec.as_deref(), false, codec)
    }

    pub(crate) fn contains_any_codec(&self, codecs: &[String], container: Option<&str>, use_sub: bool) -> bool {
        self.container_matches(container, use_sub)
            && codecs
                .iter()
                .any(|codec| contains_list(self.codec.as_deref(), false, Some(codec)))
    }

    pub(crate) fn container_matches(&self, container: Option<&str>, use_sub: bool) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_segments_is_a_string_or_a_number() {
        for body in [r#"{"MinSegments":"2"}"#, r#"{"MinSegments":2}"#] {
            let p: TranscodingProfile = serde_json::from_str(body).unwrap();
            assert_eq!(p.min_segments.and_then(|m| m.get()), Some(2), "{body}");
        }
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

    #[test]
    fn a_count_that_is_not_a_number_has_no_value() {
        assert_eq!(Count("many".into()).get(), None);
    }

    #[test]
    fn a_direct_play_profile_takes_audio_only_for_audio_or_video_kinds() {
        let video = DirectPlayProfile { kind: "Video".into(), audio_codec: Some("aac".into()), ..Default::default() };
        let photo = DirectPlayProfile { kind: "Photo".into(), audio_codec: Some("aac".into()), ..Default::default() };
        assert!(video.supports_audio_codec(Some("aac")));
        assert!(!photo.supports_audio_codec(Some("aac")));
    }
}
