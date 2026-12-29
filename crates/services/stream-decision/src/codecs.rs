//! Which codecs and their profiles a device takes, and the reasons a stream fails them.

use larafin_media_source::{MediaSourceJson, MediaStreamJson};

use crate::conditions::{video_audio_condition_ok, video_condition_ok};
use crate::containers::contains_container;
use crate::profile::{CodecProfile, DeviceProfile, ProfileCondition};
use crate::reasons::reason_for;

/// Whether the codec profile is a video one naming `codec` (its codec list is comma separated).
pub(crate) fn video_codec_profile(profile: &CodecProfile, codec: &str) -> bool {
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

pub(crate) fn video_failures(conditions: &[ProfileCondition], video: Option<&MediaStreamJson>, source: &MediaSourceJson) -> u32 {
    conditions
        .iter()
        .filter(|c| !video_condition_ok(c, video, source))
        .fold(0, |r, c| r | reason_for(&c.property))
}

/// Jellyfin's GetCompatibilityVideoCodec.
pub(crate) fn video_codec_failures(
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
pub(crate) fn container_failures(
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
pub(crate) fn video_audio_failures(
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
    use crate::fixtures::{cond, source, stream};
    use crate::profile::{ContainerProfile, DirectPlayProfile};
    use crate::reasons;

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

    #[test]
    fn a_video_codec_above_the_profiles_level_fails_its_level_reason() {
        let profile = DeviceProfile { codec_profiles: vec![CodecProfile { kind: "Video".into(), codec: Some("h264".into()), conditions: vec![cond("VideoLevel", "LessThanEqual", "40")], ..Default::default() }], ..Default::default() };
        let video = stream("Video", Some(51.0), false, "SDR");
        assert_eq!(video_codec_failures(&profile, Some("mkv"), &video, &source(vec![video.clone()])), reasons::VIDEO_LEVEL_NOT_SUPPORTED);
    }

    #[test]
    fn a_video_codec_within_the_profiles_level_has_no_failure() {
        let profile = DeviceProfile { codec_profiles: vec![CodecProfile { kind: "Video".into(), codec: Some("h264".into()), conditions: vec![cond("VideoLevel", "LessThanEqual", "40")], ..Default::default() }], ..Default::default() };
        let video = stream("Video", Some(40.0), false, "SDR");
        assert_eq!(video_codec_failures(&profile, Some("mkv"), &video, &source(vec![video.clone()])), 0);
    }

    #[test]
    fn a_container_profile_with_a_taller_video_fails_the_resolution_reason() {
        let profile = DeviceProfile { container_profiles: vec![ContainerProfile { kind: "Video".into(), container: Some("mkv".into()), conditions: vec![cond("Height", "LessThanEqual", "1080")] }], ..Default::default() };
        let mut video = stream("Video", None, false, "SDR");
        video.height = Some(2160);
        assert_eq!(container_failures(&profile, Some("mkv"), Some(&video), &source(vec![video.clone()])), reasons::VIDEO_RESOLUTION_NOT_SUPPORTED);
    }

    #[test]
    fn a_container_profile_with_a_fitting_video_has_no_failure() {
        let profile = DeviceProfile { container_profiles: vec![ContainerProfile { kind: "Video".into(), container: Some("mkv".into()), conditions: vec![cond("Height", "LessThanEqual", "1080")] }], ..Default::default() };
        let mut video = stream("Video", None, false, "SDR");
        video.height = Some(720);
        assert_eq!(container_failures(&profile, Some("mkv"), Some(&video), &source(vec![video.clone()])), 0);
    }

    #[test]
    fn audio_with_more_channels_than_a_profile_allows_fails_the_channels_reason() {
        let profile = DeviceProfile { codec_profiles: vec![CodecProfile { kind: "VideoAudio".into(), codec: Some("aac".into()), conditions: vec![cond("AudioChannels", "LessThanEqual", "2")], ..Default::default() }], ..Default::default() };
        let mut audio = stream("Audio", None, false, "Unknown");
        audio.codec = Some("aac".into());
        audio.channels = Some(6);
        assert_eq!(video_audio_failures(&profile, Some("mkv"), Some("aac"), &audio, None), reasons::AUDIO_CHANNELS_NOT_SUPPORTED);
    }

    #[test]
    fn audio_within_the_channels_a_profile_allows_has_no_failure() {
        let profile = DeviceProfile { codec_profiles: vec![CodecProfile { kind: "VideoAudio".into(), codec: Some("aac".into()), conditions: vec![cond("AudioChannels", "LessThanEqual", "2")], ..Default::default() }], ..Default::default() };
        let mut audio = stream("Audio", None, false, "Unknown");
        audio.codec = Some("aac".into());
        audio.channels = Some(2);
        assert_eq!(video_audio_failures(&profile, Some("mkv"), Some("aac"), &audio, None), 0);
    }
}
