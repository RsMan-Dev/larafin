//! What a device profile says it can take, one line per video codec, for the logs.

use crate::codecs::video_codec_profile;
use crate::profile::{DeviceProfile, ProfileCondition};

/// The video codecs `capabilities` describes.
pub(crate) const LOGGED_CODECS: [&str; 4] = ["h264", "hevc", "av1", "vp9"];

/// One line of what the profile says of each video codec: the profiles and ranges its codec profiles allow, the largest
/// width, height and level, and whether a direct play profile names it. `-` where the profile says nothing.
pub fn capabilities(profile: &DeviceProfile) -> String {
    LOGGED_CODECS.iter().map(|codec| codec_capabilities(profile, codec)).collect::<Vec<_>>().join(" ")
}

pub(crate) fn codec_capabilities(profile: &DeviceProfile, codec: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{CodecProfile, DirectPlayProfile};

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
    fn an_empty_profile_says_nothing_of_any_codec() {
        assert_eq!(
            capabilities(&DeviceProfile::default()),
            "h264: profile=- range=- max=-x- level<=- direct=false hevc: profile=- range=- max=-x- level<=- direct=false av1: profile=- range=- max=-x- level<=- direct=false vp9: profile=- range=- max=-x- level<=- direct=false"
        );
    }
}
