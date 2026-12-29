//! A track of a probed file as Jellyfin sends it: the stored probe, with the labels clients show for it.

use larafin_media_source::{MediaStreamJson, english_name, stream_labels, terminology_code};

use crate::models::{MediaStream, TEXT_SUBTITLE_CODECS};
pub use crate::models::video_color_range;

/// Adds the labels clients show in track menus, derived from the stored probe.
pub fn from_model(s: &MediaStream, culture: &str) -> MediaStreamJson {
    let (video_range, video_range_type) = video_color_range(s);
    let video = s.kind == "Video";
    let subtitle = s.kind == "Subtitle";
    let labels = matches!(s.kind.as_str(), "Audio" | "Subtitle").then(|| stream_labels(culture));
    let text = TEXT_SUBTITLE_CODECS.contains(&s.codec.as_deref().unwrap_or_default());
    let codec = s.codec.as_deref().unwrap_or_default().to_ascii_lowercase();
    let image = codec.contains("pgs") || codec.contains("dvdsub") || codec.contains("vobsub") || codec == "sup";
    let language = s.language.as_deref().map(terminology_code);
    let localized_language = language.as_deref().filter(|_| !video).and_then(english_name).map(str::to_owned);
    let layout = s.channel_layout.as_deref().map(|l| l.split('(').next().unwrap_or(l).to_owned());
    let mut out = MediaStreamJson {
        index: s.index,
        kind: s.kind.clone(),
        codec: s.codec.clone(),
        language,
        title: s.title.clone(),
        file_name: s.file_name.clone(),
        mime_type: s.mime_type.clone(),
        is_default: s.is_default,
        is_forced: s.is_forced,
        is_external: s.is_external,
        is_hearing_impaired: s.is_hearing_impaired.unwrap_or(false),
        uploaded: s.uploaded,
        channels: s.channels,
        channel_layout: layout,
        bit_rate: s.bit_rate,
        bit_depth: s.bit_depth,
        sample_rate: s.sample_rate,
        width: s.width,
        height: s.height,
        average_frame_rate: s.average_frame_rate,
        real_frame_rate: s.real_frame_rate,
        profile: s.profile.clone(),
        level: s.level,
        pixel_format: s.pixel_format.clone(),
        color_primaries: s.color_primaries.clone(),
        color_space: s.color_space.clone(),
        color_transfer: s.color_transfer.clone(),
        aspect_ratio: s.aspect_ratio.clone().filter(|_| video),
        ref_frames: s.ref_frames,
        time_base: s.time_base.clone(),
        is_interlaced: s.is_interlaced.unwrap_or(false),
        path: s.path.clone(),
        // ffprobe reports is_avc for H.264 only; Jellyfin omits the null for every other codec.
        // shortcut: an Annex B H.264 stream (MPEG-TS) is reported true here, false by ffprobe; store is_avc if a profile needs it.
        is_avc: (video && s.codec.as_deref() == Some("h264")).then(|| s.is_avc.unwrap_or(true)),
        display_title: String::new(),
        is_text_subtitle_stream: text,
        // Jellyfin's StreamSupportsExternalStream: external files, text, PGS and VobSub tracks.
        supports_external_stream: s.is_external || (subtitle && (text || image)),
        video_range,
        video_range_type,
        audio_spatial_format: match (s.kind == "Audio", s.profile.as_deref().map(str::to_lowercase)) {
            (true, Some(p)) if p.contains("dolby atmos") => "DolbyAtmos",
            (true, Some(p)) if p.contains("dts:x") => "DTSX",
            _ => "None",
        },
        is_anamorphic: video.then(|| s.is_anamorphic.unwrap_or(false)),
        reference_frame_rate: s.average_frame_rate.filter(|r| *r < 1000.0).or(s.real_frame_rate).filter(|_| video),
        localized_default: labels.map(|l| l[0]),
        localized_external: labels.map(|l| l[1]),
        localized_hearing_impaired: subtitle.then(|| labels.map(|l| l[2])).flatten(),
        localized_forced: subtitle.then(|| labels.map(|l| l[3])).flatten(),
        localized_undefined: subtitle.then(|| labels.map(|l| l[4])).flatten(),
        is_original: s.is_original,
        localized_language,
        localized_original: (s.kind == "Audio").then(|| "Original".to_owned()),
        delivery_method: None,
        delivery_url: None,
        is_external_url: None,
        codec_tag: s.codec_tag.clone(),
        dv_version_major: s.dv_version_major,
        dv_version_minor: s.dv_version_minor,
        dv_profile: s.dv_profile,
        dv_level: s.dv_level,
        rpu_present_flag: s.rpu_present_flag,
        el_present_flag: s.el_present_flag,
        bl_present_flag: s.bl_present_flag,
        dv_bl_signal_compatibility_id: s.dv_bl_signal_compatibility_id,
        hdr10_plus_present_flag: s.hdr10_plus_present_flag,
        score: None,
    };
    out.display_title = out.title_for_display();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(kind: &str, codec: &str) -> MediaStream {
        MediaStream { kind: kind.into(), codec: Some(codec.into()), ..Default::default() }
    }

    #[test]
    fn tracks_read_as_jellyfin_sends_them() {
        let audio = MediaStream { language: Some("fre".into()), profile: Some("LC".into()), channel_layout: Some("5.1(side)".into()), channels: Some(6), is_default: true, ..stream("Audio", "aac") };
        let a = from_model(&audio, "fr-FR");
        assert_eq!((a.language.as_deref(), a.channel_layout.as_deref()), (Some("fra"), Some("5.1")));
        assert_eq!(a.display_title, "French - AAC - 5.1 - Par défaut");
        let dts = MediaStream { title: Some("VF DTS".into()), channels: Some(6), ..stream("Audio", "dca") };
        assert_eq!(from_model(&dts, "en-US").display_title, "VF DTS - 6 ch");
        let srt = MediaStream { language: Some("fre".into()), is_forced: true, is_external: true, ..stream("Subtitle", "subrip") };
        let s = from_model(&srt, "en-US");
        assert_eq!(s.display_title, "French - Forced - SUBRIP - External");
        assert!(s.supports_external_stream);
        let pgs = from_model(&stream("Subtitle", "PGSSUB"), "en-US");
        assert_eq!((pgs.display_title.as_str(), pgs.supports_external_stream), ("Undefined - PGSSUB", true));
        let video = MediaStream { width: Some(1920), height: Some(800), ..stream("Video", "h264") };
        let v = from_model(&video, "en-US");
        assert_eq!((v.display_title.as_str(), v.supports_external_stream), ("1080p H264 SDR", false));
        assert_eq!((v.is_avc, from_model(&stream("Video", "hevc"), "en-US").is_avc), (Some(true), None));
    }

    #[test]
    fn dolby_vision_ranges_follow_jellyfin() {
        let pq = |profile: i64, compat: i64| MediaStream {
            dv_profile: Some(profile), dv_bl_signal_compatibility_id: Some(compat), rpu_present_flag: Some(1), bl_present_flag: Some(1),
            color_transfer: Some("smpte2084".into()), color_space: Some("bt2020nc".into()), color_primaries: Some("bt2020".into()),
            width: Some(3840), height: Some(2160), ..stream("Video", "hevc")
        };
        let p81 = from_model(&pq(8, 1), "en-US");
        assert_eq!((p81.video_range, p81.video_range_type), ("HDR", "DOVIWithHDR10"));
        assert_eq!(p81.display_title, "4K HEVC Dolby Vision Profile 8.1 (HDR10)");
        assert_eq!(video_color_range(&MediaStream { hdr10_plus_present_flag: Some(true), ..pq(8, 1) }), ("HDR", "DOVIWithHDR10Plus"));
        assert_eq!(video_color_range(&MediaStream { color_primaries: Some("bt709".into()), ..pq(8, 1) }), ("HDR", "DOVIInvalid"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: None, ..pq(5, 0) }), ("HDR", "DOVI"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: None, ..pq(8, 2) }), ("SDR", "DOVIWithSDR"));
        assert_eq!(video_color_range(&MediaStream { rpu_present_flag: None, hdr10_plus_present_flag: Some(true), ..pq(8, 1) }), ("HDR", "HDR10Plus"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: Some("arib-std-b67".into()), ..stream("Video", "hevc") }), ("HDR", "HLG"));
    }
}
