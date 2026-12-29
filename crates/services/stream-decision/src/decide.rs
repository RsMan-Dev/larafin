//! The decision for a video and its audio: the direct play profile, the transcoding profile, and the bitrates they set.

use larafin_media_source::{MediaSourceJson, MediaStreamJson, csv};

use crate::audio::{audio_bitrate, candidates, default_audio, is_secondary};
use crate::containers::single_container;
use crate::plan::{Choice, Method, Plan, eq};
use crate::profile::{CodecProfile, TranscodingProfile};
use crate::subtitles::{default_subtitle, subtitle_profile};
use crate::video::{direct_play_profile, transcode_profile};
use crate::{codecs, conditions, reasons};
pub(crate) const HLS_VIDEO: [&str; 4] = ["h264", "hevc", "vp9", "av1"];
pub const HLS_AUDIO_TS: [&str; 4] = ["aac", "ac3", "eac3", "mp3"];
pub const HLS_AUDIO_MP4: [&str; 9] = ["aac", "ac3", "eac3", "mp3", "alac", "flac", "opus", "dts", "truehd"];

pub(crate) fn stream<'s>(source: &'s MediaSourceJson, kind: &str, index: i64) -> Option<&'s MediaStreamJson> {
    source.media_streams.iter().find(|s| s.kind == kind && s.index == Some(index))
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
    let mut reasons = if exceeded { reasons::CONTAINER_BITRATE_EXCEEDS_LIMIT } else { 0 };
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
                plan.audio_codecs = csv(chosen.and_then(|d| d.audio_codec.as_deref()).unwrap_or_default());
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
            if plan.reasons & (reasons::VIDEO_REASONS | reasons::CONTAINER_BITRATE_EXCEEDS_LIMIT) != 0 {
                plan.apply_conditions(&t.conditions, None);
            }
        }
    source.container = single_container(source.container.as_deref(), p, chosen);
    plan
}

/// Jellyfin's `SetStreamInfoOptionsFromTranscodingProfile`.
pub(crate) fn from_transcoding_profile(source: &mut MediaSourceJson, plan: &mut Plan, t: &TranscodingProfile) {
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
pub(crate) fn build_stream(
    plan: &mut Plan, c: &Choice, source: &mut MediaSourceJson, video: Option<&MediaStreamJson>, mut audio: Option<MediaStreamJson>,
    candidates: &[MediaStreamJson], container: Option<&str>, video_codec: Option<&str>, audio_codec: Option<&str>,
) {
    let p = c.profile;
    let hls = eq(plan.protocol.as_deref(), Some("hls"));
    let mut video_codecs = csv(video_codec.unwrap_or_default());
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
    let mut audio_codecs = csv(audio_codec.unwrap_or_default());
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
    let direct_failures = supported.map_or(0, |s| codecs::video_audio_failures(p, container, s.codec.as_deref(), s, Some(false)));
    plan.reasons |= direct_failures;
    if audio.is_some() && supported.is_none() {
        plan.reasons |= reasons::AUDIO_CODEC_NOT_SUPPORTED;
    }
    let direct = supported.filter(|_| !exceeds && direct_failures == 0 && plan.reasons & reasons::CONTAINER_BITRATE_EXCEEDS_LIMIT == 0).cloned();
    if exceeds {
        // Jellyfin writes the down-mix into the source's own track, which the client then reads.
        let target = default_audio(source, plan.audio_stream_index).and_then(|t| t.index);
        if let Some(track) = source.media_streams.iter_mut().find(|s| s.kind == "Audio" && target.is_some() && s.index == target) {
            plan.reasons |= reasons::AUDIO_CHANNELS_NOT_SUPPORTED;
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
            && cp.apply_conditions.iter().all(|a| conditions::video_condition_ok(a, video, source))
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
                && cp.apply_conditions.iter().all(|x| conditions::video_audio_condition_ok(x, a, secondary))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{choice, source, stream};
    use crate::profile::{DeviceProfile, DirectPlayProfile, TranscodingProfile};

    fn mkv_source() -> MediaSourceJson {
        let mut src = source(vec![stream("Video", None, false, "SDR")]);
        src.container = Some("mkv".into());
        src
    }

    #[test]
    fn a_file_the_device_plays_as_it_is_is_direct_played() {
        let profile = DeviceProfile { direct_play_profiles: Some(vec![DirectPlayProfile { kind: "Video".into(), container: Some("mkv".into()), video_codec: Some("h264".into()), ..Default::default() }]), ..Default::default() };
        let plan = decide(&mut mkv_source(), &choice(&profile));
        assert_eq!((plan.method, plan.container.as_deref(), plan.protocol.as_deref()), (Method::DirectPlay, Some("mkv"), Some("http")));
    }

    #[test]
    fn a_device_without_a_direct_play_profile_is_told_why_it_cannot_direct_play() {
        let plan = decide(&mut mkv_source(), &choice(&DeviceProfile::default()));
        assert_eq!(plan.method, Method::Transcode);
        assert_ne!(plan.reasons & reasons::DIRECT_PLAY_ERROR, 0);
    }

    #[test]
    fn a_transcoding_profile_gives_the_container_of_the_transcode() {
        let profile = DeviceProfile { transcoding_profiles: vec![TranscodingProfile { kind: "Video".into(), container: Some("ts".into()), protocol: Some("hls".into()), ..Default::default() }], ..Default::default() };
        let plan = decide(&mut mkv_source(), &choice(&profile));
        assert_eq!((plan.method, plan.container.as_deref(), plan.protocol.as_deref()), (Method::Transcode, Some("ts"), Some("hls")));
    }
}
