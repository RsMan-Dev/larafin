//! The conditions of a profile checked against a stream: numbers, names, flags and video ranges.

use std::str::FromStr;

use larafin_media_source::{MediaSourceJson, MediaStreamJson};

use crate::profile::ProfileCondition;

pub(crate) const VIDEO_RANGE_TYPES: [&str; 13] = [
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
pub(crate) fn num_ok<T: FromStr + PartialOrd + Copy>(c: &ProfileCondition, current: Option<T>) -> bool {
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

pub(crate) fn str_ok(c: &ProfileCondition, current: Option<&str>) -> bool {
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

pub(crate) fn bool_ok(c: &ProfileCondition, current: Option<bool>) -> bool {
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
pub(crate) fn range_ok(c: &ProfileCondition, current: Option<&str>) -> bool {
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
pub(crate) fn video_condition_ok(c: &ProfileCondition, video: Option<&MediaStreamJson>, source: &MediaSourceJson) -> bool {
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
pub(crate) fn video_audio_condition_ok(c: &ProfileCondition, audio: &MediaStreamJson, is_secondary: Option<bool>) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{cond, source, stream};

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
    fn audio_with_more_channels_than_a_condition_allows_is_refused() {
        let mut audio = stream("Audio", None, false, "Unknown");
        audio.channels = Some(6);
        assert!(!video_audio_condition_ok(&cond("AudioChannels", "LessThanEqual", "2"), &audio, None));
    }

    #[test]
    fn audio_within_a_condition_is_admitted() {
        let mut audio = stream("Audio", None, false, "Unknown");
        audio.channels = Some(2);
        assert!(video_audio_condition_ok(&cond("AudioChannels", "LessThanEqual", "2"), &audio, None));
    }
}
