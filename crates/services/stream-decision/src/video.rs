//! The video side of a decision: the direct play profile that fits, and the transcoding profile to encode with.

use larafin_media_source::{MediaSourceJson, MediaStreamJson, csv};

use crate::audio::is_secondary;
use crate::plan::{Choice, Method, eq};
use crate::profile::{DirectPlayProfile, TranscodingProfile};
use crate::subtitles::subtitle_profile;
use crate::{codecs, conditions, containers, reasons};
/// Jellyfin's `GetVideoDirectPlayProfile`: the best direct play profile, or why none fits.
pub(crate) fn direct_play_profile<'p>(
    c: &Choice<'p>, source: &MediaSourceJson, video: Option<&MediaStreamJson>, candidates: &[MediaStreamJson], subtitle: Option<&MediaStreamJson>,
    dp_ok: bool, ds_ok: bool,
) -> (Option<&'p DirectPlayProfile>, Option<Method>, Option<i64>, u32) {
    let p = c.profile;
    let container = source.container.as_deref();
    let container_reasons = codecs::container_failures(p, container, video, source);
    let video_reasons = video.map_or(0, |v| codecs::video_codec_failures(p, container, v, source));
    let audio_reasons = |a: &MediaStreamJson| {
        let external = if a.is_external { reasons::AUDIO_IS_EXTERNAL } else { 0 };
        codecs::video_audio_failures(p, container, a.codec.as_deref(), a, Some(is_secondary(source, a).unwrap_or(false))) | external
    };
    let subtitle_reasons = subtitle.map_or(0, |s| {
        let method = subtitle_profile(source, s, &p.subtitle_profiles, Method::DirectPlay, container, None).method;
        if ["Drop", "External", "Embed"].iter().any(|m| m.eq_ignore_ascii_case(&method)) { 0 } else { reasons::SUBTITLE_CODEC_NOT_SUPPORTED }
    });
    let rankings = [reasons::VIDEO_CODEC_NOT_SUPPORTED, reasons::VIDEO_CODEC_REASONS, reasons::AUDIO_CODEC_NOT_SUPPORTED, reasons::AUDIO_CODEC_REASONS, reasons::CONTAINER_REASONS];
    let mut container_supported = false;
    let mut analyzed = p.direct_play_profiles.iter().flatten().filter(|d| d.kind.eq_ignore_ascii_case("Video")).enumerate().map(|(order, d)| {
        let mut why = 0;
        if d.supports_container(container) {
            container_supported = true;
        } else {
            why |= reasons::CONTAINER_NOT_SUPPORTED;
        }
        if !d.supports_video_codec(video.and_then(|v| v.codec.as_deref())) {
            why |= reasons::VIDEO_CODEC_NOT_SUPPORTED;
        }
        let selected = candidates.iter().find(|a| d.supports_audio_codec(a.codec.as_deref()));
        if selected.is_none() && !candidates.is_empty() {
            why |= reasons::AUDIO_CODEC_NOT_SUPPORTED;
        }
        let mut failure = why | container_reasons | subtitle_reasons;
        if failure & reasons::VIDEO_CODEC_NOT_SUPPORTED == 0 {
            failure |= video_reasons;
        }
        if failure & reasons::AUDIO_CODEC_NOT_SUPPORTED == 0 {
            failure |= selected.map_or(0, audio_reasons);
        }
        let method = if failure == 0 && dp_ok && source.supports_direct_play {
            Some(Method::DirectPlay)
        } else if failure & !reasons::DIRECT_STREAM_REASONS == 0 && ds_ok && source.supports_direct_stream {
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
    let why = analyzed.iter().find(|a| !container_supported || a.3 & reasons::CONTAINER_NOT_SUPPORTED == 0).map_or(0, |a| a.3);
    (None, None, None, if why == 0 { reasons::DIRECT_PLAY_ERROR } else { why })
}

/// Jellyfin's `GetVideoTranscodeProfile`: the first streaming profile that copies the most. An H.264 video, or one to encode, goes
/// in MPEG-TS when the client takes it: that stream alone goes from the copy to an encoding, and from a size to another, as the
/// link asks, without starting again. fMP4 is left for what MPEG-TS cannot carry to a browser: HEVC, AV1 and VP9 as they are.
pub(crate) fn transcode_profile<'p>(c: &Choice<'p>, source: &MediaSourceJson, video: Option<&MediaStreamJson>, audio: Option<&MediaStreamJson>) -> Option<&'p TranscodingProfile> {
    if !(source.supports_transcoding || source.supports_direct_stream) {
        return None;
    }
    let p = c.profile;
    let streaming = |t: &&TranscodingProfile| {
        t.kind.eq_ignore_ascii_case("Video")
            && t.context.as_deref().is_none_or(|x| x.eq_ignore_ascii_case("Streaming"))
            && audio.is_none_or(|a| t.apply_conditions.iter().all(|c| conditions::video_audio_condition_ok(c, a, Some(false))))
    };
    p.transcoding_profiles.iter().filter(streaming).min_by_key(|t| {
        let container = t.container.as_deref();
        let mut rank = (3, true, 3);
        let over = c.max_bitrate.zip(source.bitrate).is_some_and(|(max, rate)| rate > max);
        let copied = video.filter(|v| c.allow_video_stream_copy && !over && containers::contains_container(t.video_codec.as_deref(), v.codec.as_deref()));
        if let Some(v) = copied {
            rank.0 = if codecs::video_codec_failures(p, container, v, source) == 0 { 1 } else { 2 };
        }
        if video.is_some() && rank.0 > 1 {
            rank.0 = 2;
        }
        rank.1 = !(eq(container, Some("ts")) && eq(t.protocol.as_deref(), Some("hls")) && containers::contains_container(t.video_codec.as_deref(), Some("h264")));
        if let Some(a) = audio.filter(|_| c.allow_audio_stream_copy) {
            for codec in csv(t.audio_codec.as_deref().unwrap_or_default()).iter().map(String::as_str) {
                let same = eq(a.codec.as_deref(), Some(codec));
                let r = if codecs::video_audio_failures(p, container, Some(codec), a, Some(false)) != 0 { 3 } else if same { 1 } else { 2 };
                rank.2 = rank.2.min(r);
                if rank.2 == 1 {
                    break;
                }
            }
        }
        rank
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{choice, source, stream};
    use crate::profile::{DeviceProfile, TranscodingProfile};

    #[test]
    fn a_streaming_video_profile_is_chosen_for_a_source_that_can_be_transcoded() {
        let profile = DeviceProfile { transcoding_profiles: vec![TranscodingProfile { kind: "Video".into(), container: Some("ts".into()), ..Default::default() }], ..Default::default() };
        assert_eq!(transcode_profile(&choice(&profile), &source(Vec::new()), None, None).and_then(|t| t.container.as_deref()), Some("ts"));
    }

    #[test]
    fn a_source_that_neither_transcodes_nor_streams_has_no_transcoding_profile() {
        let profile = DeviceProfile { transcoding_profiles: vec![TranscodingProfile { kind: "Video".into(), container: Some("ts".into()), ..Default::default() }], ..Default::default() };
        let mut src = source(vec![stream("Video", None, false, "SDR")]);
        src.supports_transcoding = false;
        src.supports_direct_stream = false;
        assert!(transcode_profile(&choice(&profile), &src, None, None).is_none());
    }
}
