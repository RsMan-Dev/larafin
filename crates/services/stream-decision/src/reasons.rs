//! Why a stream fails the profile: one bit per reason, named as Jellyfin names its `TranscodeReason` flags.

pub(crate) const CONTAINER_NOT_SUPPORTED: u32 = 1 << 0;
pub(crate) const VIDEO_CODEC_NOT_SUPPORTED: u32 = 1 << 1;
pub(crate) const AUDIO_CODEC_NOT_SUPPORTED: u32 = 1 << 2;
pub(crate) const SUBTITLE_CODEC_NOT_SUPPORTED: u32 = 1 << 3;
pub(crate) const AUDIO_IS_EXTERNAL: u32 = 1 << 4;
pub(crate) const SECONDARY_AUDIO_NOT_SUPPORTED: u32 = 1 << 5;
pub(crate) const VIDEO_PROFILE_NOT_SUPPORTED: u32 = 1 << 6;
pub(crate) const VIDEO_LEVEL_NOT_SUPPORTED: u32 = 1 << 7;
pub(crate) const VIDEO_RESOLUTION_NOT_SUPPORTED: u32 = 1 << 8;
pub(crate) const VIDEO_BIT_DEPTH_NOT_SUPPORTED: u32 = 1 << 9;
pub(crate) const VIDEO_FRAMERATE_NOT_SUPPORTED: u32 = 1 << 10;
pub(crate) const REF_FRAMES_NOT_SUPPORTED: u32 = 1 << 11;
pub(crate) const ANAMORPHIC_VIDEO_NOT_SUPPORTED: u32 = 1 << 12;
pub(crate) const INTERLACED_VIDEO_NOT_SUPPORTED: u32 = 1 << 13;
pub(crate) const AUDIO_CHANNELS_NOT_SUPPORTED: u32 = 1 << 14;
pub(crate) const AUDIO_PROFILE_NOT_SUPPORTED: u32 = 1 << 15;
pub(crate) const AUDIO_SAMPLE_RATE_NOT_SUPPORTED: u32 = 1 << 16;
pub(crate) const AUDIO_BIT_DEPTH_NOT_SUPPORTED: u32 = 1 << 17;
pub(crate) const CONTAINER_BITRATE_EXCEEDS_LIMIT: u32 = 1 << 18;
pub(crate) const VIDEO_BITRATE_NOT_SUPPORTED: u32 = 1 << 19;
pub(crate) const AUDIO_BITRATE_NOT_SUPPORTED: u32 = 1 << 20;
pub(crate) const UNKNOWN_VIDEO_STREAM_INFO: u32 = 1 << 21;
pub(crate) const UNKNOWN_AUDIO_STREAM_INFO: u32 = 1 << 22;
pub(crate) const DIRECT_PLAY_ERROR: u32 = 1 << 23;
pub(crate) const VIDEO_RANGE_TYPE_NOT_SUPPORTED: u32 = 1 << 24;
pub(crate) const VIDEO_CODEC_TAG_NOT_SUPPORTED: u32 = 1 << 25;
pub(crate) const STREAM_COUNT_EXCEEDS_LIMIT: u32 = 1 << 26;

pub(crate) const CONTAINER_REASONS: u32 = CONTAINER_NOT_SUPPORTED | CONTAINER_BITRATE_EXCEEDS_LIMIT;
pub(crate) const AUDIO_CODEC_REASONS: u32 = AUDIO_BITRATE_NOT_SUPPORTED
    | AUDIO_CHANNELS_NOT_SUPPORTED
    | AUDIO_PROFILE_NOT_SUPPORTED
    | AUDIO_SAMPLE_RATE_NOT_SUPPORTED
    | SECONDARY_AUDIO_NOT_SUPPORTED
    | AUDIO_BIT_DEPTH_NOT_SUPPORTED
    | AUDIO_IS_EXTERNAL;
pub(crate) const AUDIO_REASONS: u32 = AUDIO_CODEC_NOT_SUPPORTED | AUDIO_CODEC_REASONS;
pub(crate) const VIDEO_CODEC_REASONS: u32 = VIDEO_RESOLUTION_NOT_SUPPORTED
    | ANAMORPHIC_VIDEO_NOT_SUPPORTED
    | INTERLACED_VIDEO_NOT_SUPPORTED
    | VIDEO_BIT_DEPTH_NOT_SUPPORTED
    | VIDEO_BITRATE_NOT_SUPPORTED
    | VIDEO_FRAMERATE_NOT_SUPPORTED
    | VIDEO_LEVEL_NOT_SUPPORTED
    | REF_FRAMES_NOT_SUPPORTED
    | VIDEO_RANGE_TYPE_NOT_SUPPORTED
    | VIDEO_PROFILE_NOT_SUPPORTED;
pub(crate) const VIDEO_REASONS: u32 = VIDEO_CODEC_NOT_SUPPORTED | VIDEO_CODEC_REASONS;
pub(crate) const DIRECT_STREAM_REASONS: u32 = AUDIO_REASONS | CONTAINER_NOT_SUPPORTED | VIDEO_CODEC_TAG_NOT_SUPPORTED;

pub(crate) const REASON_NAMES: [(u32, &str); 27] = [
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

/// Flag names in ascending bit order.
pub fn reason_names(reasons: u32) -> Vec<&'static str> {
    REASON_NAMES
        .iter()
        .filter(|(bit, _)| reasons & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// Jellyfin's GetTranscodeReasonForFailedCondition; properties without a reason yield 0.
pub(crate) fn reason_for(property: &str) -> u32 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_property_names_its_reason() {
        assert_eq!(reason_for("Width"), VIDEO_RESOLUTION_NOT_SUPPORTED);
        assert_eq!(reason_for("audioBitrate"), AUDIO_BITRATE_NOT_SUPPORTED);
    }

    #[test]
    fn a_property_without_a_reason_has_none() {
        assert_eq!(reason_for("PacketLength"), 0);
    }

    #[test]
    fn no_flags_name_no_reasons() {
        assert!(reason_names(0).is_empty());
    }
}
