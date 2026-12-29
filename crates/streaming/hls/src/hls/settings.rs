use larafin_abr::SEGMENT_SECONDS;
use larafin_db::{Item, Media, MediaStream};

use super::bitrate::{audio_bitrate, scale_bitrate, video_bitrate};
use super::codecs::{shift, shows_range, text, within_codec_limits};
use super::output::Output;
use super::planner::Plan;
use crate::translate::{encoded_max, normalize, resize};
#[cfg(test)]
use crate::hardware;

/// Containers ffmpeg seeks by an index to the asked key frame; in MPEG-TS it lands further, so that video is encoded.
const COPY_CONTAINERS: [&str; 5] = ["mkv", "mp4", "m4v", "mov", "webm"];

/// Jellyfin's `CanStreamCopyVideo` and `CanStreamCopyAudio`, then the encoder settings of `EncodingHelper`.
pub(crate) fn planned(item: &Item, o: &Output, options: &crate::hardware::Options) -> Plan {
    planned_media(item.media_data(), o, options)
}

/// `planned` for the file's `media`, as the tests plan a file that has no `Item` to load.
pub(crate) fn planned_media(media: Option<&Media>, o: &Output, options: &crate::hardware::Options) -> Plan {
    let streams = media.map_or(&[][..], |m| m.streams.as_slice());
    let find = |kind: &str, index: Option<i64>| {
        streams
            .iter()
            .find(|s| s.kind == kind && index.is_none_or(|i| s.index == Some(i)))
    };
    let list = |codecs: &Option<String>, default: &str| -> Vec<String> {
        codecs
            .as_deref()
            .unwrap_or(default)
            .split(',')
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| !c.is_empty())
            .collect()
    };
    let (mut videos, mut audios) = (list(&o.video_codec, "h264"), list(&o.audio_codec, "aac"));
    // ShiftVideoCodecsIfNeeded: codecs the server may not encode go last, still copied when the source has them.
    shift(&mut videos, |c| {
        (matches!(c, "hevc" | "h265") && !options.allow_hevc_encoding) || (c == "av1" && !options.allow_av1_encoding)
    });
    // Without a SubtitleMethod, as `playback_info` writes the URL: image tracks are drawn, text ones are sent apart.
    let burn = o
        .subtitle_stream_index
        .and_then(|i| find("Subtitle", Some(i)))
        .filter(|s| {
            o.subtitle_method
                .as_deref()
                .map_or(!text(s), |m| m.eq_ignore_ascii_case("encode"))
        })
        .map(|s| {
            let mut track = s.clone();
            // The overlay maps the file's own track; a drawn text track keeps its API index for `rank`.
            if !track.is_external {
                track.index = track.index.map(|i| larafin_db::file_index(streams, i));
            }
            (
                track,
                streams
                    .iter()
                    .filter(|t| t.kind == "Subtitle" && !t.is_external && t.index < s.index)
                    .count(),
            )
        });
    let container = media.and_then(|m| m.container.as_deref()).unwrap_or_default();
    let video = find("Video", o.video_stream_index);
    let within = |max: Option<i64>, value: Option<i64>| max.is_none_or(|max| value.is_some_and(|v| v <= max));
    // shortcut: frame rate and reference frame conditions are not read, as long as no client sends them.
    let copy_video = (o.force_copy && video.is_some())
        || (o.allow_video_stream_copy != Some(false)
            && burn.is_none()
            && COPY_CONTAINERS.contains(&container)
            && video.is_some_and(|v| {
                videos.iter().any(|c| v.codec.as_deref() == Some(c))
                    && within_codec_limits(o, v)
                    && shows_range(o, v)
                    && within(o.max_width, v.width)
                    && within(o.max_height, v.height)
                    && within(o.video_bit_rate, v.bit_rate)
                    && o.max_video_bit_depth.is_none_or(|m| v.bit_depth.is_none_or(|d| d <= m))
                    && (o.require_avc != Some(true) || v.is_avc == Some(true))
                    && (o.require_non_anamorphic != Some(true) || v.is_anamorphic != Some(true))
                    && o.max_ref_frames.is_none_or(|m| v.ref_frames.is_none_or(|r| r <= m))
            }));
    let hevc = if copy_video {
        video.and_then(|v| v.codec.as_deref()) == Some("hevc")
    } else {
        matches!(videos.first().map(String::as_str), Some("hevc" | "h265"))
    };
    let video_bitrate = o
        .video_bit_rate
        .filter(|_| !copy_video)
        .map(|asked| video_bitrate(asked, video, hevc));
    let exact = (o.width.is_some() || o.height.is_some()) && video.is_some_and(|v| v.width.is_some() && v.height.is_some());
    let source_size = video.and_then(|v| Some((v.width?, v.height?)));
    // An encoded H.264 picture is bounded by the level the device declared; a copy and an HEVC encode keep the asked maximum.
    let (max_width, max_height) = if !copy_video && !hevc {
        encoded_max(o, source_size)
    } else {
        (o.max_width, o.max_height)
    };
    let (width, height) = match video_bitrate {
        // Jellyfin's OutputWidth and OutputHeight: the size asked, clamped to the maximum; without a source size, the asked one.
        _ if o.width.is_some() || o.height.is_some() => match source_size {
            Some(size) => {
                let (w, h) = resize(size, (o.width, o.height), (max_width, max_height));
                (Some(w), Some(h))
            }
            None => (max_width.or(o.width), max_height.or(o.height)),
        },
        // shortcut: Jellyfin also normalizes a missing VideoBitRate as 0 bit/s, down to 416 pixels; larafin keeps the size.
        Some(rate) => normalize(
            scale_bitrate(rate, Some(if hevc { "hevc" } else { "h264" }), "h264"),
            max_width,
            max_height,
            o.max_framerate.or(o.framerate),
        ),
        None => (max_width, max_height),
    };
    let audio = find("Audio", o.audio_stream_index).or_else(|| find("Audio", None));
    // ShiftAudioCodecsIfNeeded: HLS cannot carry DTS or TrueHD, and 2-channel AC-3 seldom plays.
    let surround = audio.map_or(6, |a| a.channels.unwrap_or(6)) >= 6;
    shift(&mut audios, |c| {
        if surround {
            matches!(c, "dts" | "truehd")
        } else {
            matches!(c, "ac3" | "eac3")
        }
    });
    let audio_map = audio
        .and_then(|a| a.index)
        // -1 is how clients say the file has no audio.
        .or(o.audio_stream_index.filter(|i| *i >= 0))
        .map_or("0:a:0?".to_owned(), |i| {
            format!("0:{}", larafin_db::file_index(streams, i))
        });
    let video_map = video.and_then(|v| v.index).map_or("0:v:0".to_owned(), |i| format!("0:{}", larafin_db::file_index(streams, i)));
    let asked = o
        .max_audio_channels
        .or(o.audio_channels)
        .or(o.transcoding_max_audio_channels);
    // The master playlist writes `AudioCodec=copy` once it knows the track is copied. A track `reproducible` does not cover is
    // never copied, even when the client asks `copy` first: it is encoded from the first segment.
    let copy_audio = o.allow_audio_stream_copy != Some(false)
        && audio.is_some_and(|a| {
            reproducible(a)
                && (audios.first().is_some_and(|c| c == "copy")
                    || (audios.iter().any(|c| a.codec.as_deref() == Some(c))
                        && within(asked, a.channels)
                        && o.audio_bit_rate.is_none_or(|b| a.bit_rate.is_none_or(|s| s <= b))
                        && o.audio_sample_rate
                            .is_none_or(|r| a.sample_rate.is_some_and(|s| s > 0 && s <= r))))
        });
    // The encoded codec: for a track `reproducible` does not cover, the first of eac3, aac, ac3 the client lists, else the
    // list's first (aac when the list is only `copy`); otherwise the list's first, with `copy` read as aac.
    let listed: Vec<&str> = audios.iter().map(String::as_str).filter(|c| *c != "copy").collect();
    let codec = match audio {
        Some(a) if !reproducible(a) => ["eac3", "aac", "ac3"]
            .into_iter()
            .find(|c| listed.contains(c))
            .or(listed.first().copied())
            .unwrap_or("aac"),
        _ => match audios.first().map(String::as_str) {
            Some("copy") | None => "aac",
            Some(first) => first,
        },
    };
    let encoder = match codec {
        "mp3" => "libmp3lame",
        "opus" => "libopus",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "flac" => "flac",
        _ => "aac",
    };
    let input = audio.and_then(|a| a.channels);
    let cap = match encoder {
        "libmp3lame" => 2,
        "ac3" | "eac3" => 6,
        _ => 8,
    };
    let channels = match (input, asked) {
        (Some(i), Some(a)) => Some(i.min(a)),
        (i, a) => i.or(a),
    };
    // Layouts HLS players handle: 3 and 4 channels go down to stereo, 5 and 7 up to 5.1 and 7.1.
    let channels = channels
        .map(|c| c.min(cap).min(o.transcoding_max_audio_channels.unwrap_or(c)))
        .map(|c| match c {
            3 | 4 => 2,
            5 => 6,
            7 => 8,
            c => c,
        });
    let audio_bitrate = audio_bitrate(o.audio_bit_rate, input.unwrap_or(0), channels.unwrap_or(0));
    let audio_out = if copy_audio {
        audio.and_then(|a| a.codec.clone()).unwrap_or_default()
    } else {
        codec.to_owned()
    };
    let audio_param = if ["alac", "ape", "flac", "mlp", "truehd", "wavpack"].contains(&audio_out.as_str()) {
        audio.and_then(|a| a.bit_rate).unwrap_or(0)
    } else {
        audio_bitrate
    };
    let (audio_codec, channels, audio_bitrate, sample_rate) = if copy_audio {
        (None, None, None, None)
    } else {
        (Some(encoder), channels, Some(audio_bitrate), o.audio_sample_rate)
    };
    let fmp4 = o
        .segment_container
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case("mp4"));
    let segment = match (video, o.segment_length) {
        (None, _) => SEGMENT_SECONDS,
        (_, Some(asked)) => asked,
        _ if copy_video => 6,
        _ => SEGMENT_SECONDS,
    };
    let mut segment_ms = i64::from(segment) * 1000;
    // As DynamicHlsController: an encoded fractional frame rate (23.976) stretches the segments to whole frames.
    if let Some(fps) = o
        .max_framerate
        .or(o.framerate)
        .filter(|f| !copy_video && *f > 0.0 && (f - (f + 0.001).floor()).abs() > 0.001)
    {
        segment_ms = (segment_ms as f64 * (fps.ceil() / fps)).ceil() as i64;
    }
    Plan {
        copy_video,
        keyed: copy_video,
        hevc,
        fmp4,
        m2ts: o.enable_mpegts_m2ts_mode == Some(true) && !fmp4,
        opening: None,
        exact,
        segment_ms,
        width,
        height,
        video_bitrate,
        video: crate::hardware::Video::software(hevc),
        burn,
        audio: audio.cloned(),
        audio_map,
        video_map,
        audio_codec,
        channels,
        audio_bitrate,
        sample_rate,
        audio_out,
        audio_param,
        fps: video.and_then(|v| v.real_frame_rate.or(v.average_frame_rate)),
    }
}

/// The plan the request gets with its own settings (`planned`), for a keyed copy whose encoder cannot put its key frames
/// where asked (`Video::gop_only`): the copy goes on.
pub(crate) fn uncapped(item: &Item, o: &Output, options: &crate::hardware::Options) -> Plan {
    planned(item, o, options)
}

/// Whether a track is re-encoded in its own codec, profile, channels and sample rate at a lower rate: AAC (LC or HE), AC-3 and
/// E-AC-3 up to 5.1, MP3 up to stereo. Any other track (TrueHD, DTS, FLAC, PCM, Opus, Atmos, more channels) is never copied when the
/// stream is transcoded: `planned_media` encodes it from the first segment, in a codec the client lists.
fn reproducible(track: &MediaStream) -> bool {
    let channels = track.channels.unwrap_or(6);
    // The other layouts are encoded in another one (`planned_media`).
    if !matches!(channels, 1 | 2 | 6 | 8) {
        return false;
    }
    match track.codec.as_deref() {
        Some("aac") => true,
        // ffmpeg encodes no Atmos: the player would see the format change at the first low rung.
        Some("ac3" | "eac3") => channels <= 6 && !track.profile.as_deref().is_some_and(|p| p.to_ascii_lowercase().contains("atmos")),
        Some("mp3") => channels <= 2,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::hls::fixtures::{media_of, source, truehd_plan};

    /// Atmos and the layouts encoded in another one are not reproduced: they are encoded from the first segment.
    #[test]
    fn atmos_and_odd_layouts_are_not_reproducible() {
        let atmos = larafin_db::MediaStream { profile: Some("Dolby Digital Plus + Dolby Atmos".to_owned()), ..source("eac3", 6, 48_000) };
        assert!(!super::reproducible(&atmos));
        assert!(!super::reproducible(&source("ac3", 5, 48_000)));
        assert!(super::reproducible(&source("eac3", 6, 48_000)));
    }

    /// A TrueHD source is never copied when transcoded: encoded from the first segment in E-AC-3 when the client lists it.
    #[test]
    fn a_truehd_source_is_encoded_not_copied() {
        for codecs in ["aac,ac3,eac3", "copy,aac,ac3,eac3"] {
            let plan = truehd_plan(codecs, None);
            assert_eq!(plan.audio_codec, Some("eac3"), "encoder for {codecs}");
            assert_eq!(plan.channels, Some(6), "channels for {codecs}");
            assert_eq!(plan.audio_out, "eac3", "format for {codecs}");
            assert_eq!(plan.audio_bitrate, Some(640_000), "full-rate bitrate for {codecs}");
        }
        assert_eq!(truehd_plan("aac", None).audio_codec, Some("aac"), "only aac listed");
        assert_eq!(truehd_plan("copy", None).audio_codec, Some("aac"), "copy alone has no codec to encode");
    }

    /// The copy rule: an AC-3 5.1 source is still copied with `copy` first, and a TrueHD one under `allow_audio_stream_copy=false`
    /// is encoded in the same way.
    #[test]
    fn a_reproducible_source_is_still_copied() {
        let media = media_of(vec![source("ac3", 6, 48_000)]);
        let asked = super::Output { audio_codec: Some("aac,ac3,eac3".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_out.as_str()), (None, "ac3"));
        let copy_first = super::Output { audio_codec: Some("copy,aac".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &copy_first, &super::hardware::Options::default());
        assert_eq!(plan.audio_codec, None, "copy first");
        let truehd = truehd_plan("aac,ac3,eac3", Some(false));
        assert_eq!(truehd.audio_codec, Some("eac3"));
    }

    /// The full-rate E-AC-3 5.1 bitrate is the planner's 640 kbit/s when nothing asks less.
    #[test]
    fn an_eac3_5_1_plan_is_planned_at_640_kbit_s() {
        let media = media_of(vec![source("eac3", 6, 48_000)]);
        let asked = super::Output { audio_codec: Some("eac3".to_owned()), ..Default::default() };
        let plan = super::planned_media(Some(&media), &asked, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_bitrate, plan.audio_param), (None, None, 640_000), "copied: rate kept as param");
        let encoded = super::Output { allow_audio_stream_copy: Some(false), ..asked };
        let plan = super::planned_media(Some(&media), &encoded, &super::hardware::Options::default());
        assert_eq!((plan.audio_codec, plan.audio_bitrate), (Some("eac3"), Some(640_000)));
    }
}
