//! The URL the client opens for a decided stream, with the parameters Jellyfin's `StreamInfo.ToUrl` writes.

use std::fmt::Write;

use larafin_media_source::MediaSourceJson;

use crate::plan::{Plan, eq};
use crate::reasons;

/// Bytes a query value cannot hold as is.
const QUERY_VALUE: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'&').add(b'+').add(b'/').add(b'=').add(b'?');

impl Plan {
    /// Jellyfin's `StreamInfo.ToUrl`: the same parameters, in the same order.
    pub fn url(&self, source: &MediaSourceJson, item_id: &str, device_id: &str, play_session_id: &str, token: &str) -> String {
        let hls = eq(self.protocol.as_deref(), Some("hls"));
        let container = self.container.as_deref().filter(|c| !c.is_empty());
        let mut u = format!("/videos/{item_id}");
        match (hls, container) {
            (true, _) => u.push_str("/master.m3u8?"),
            (false, Some(c)) => _ = write!(u, "/stream.{c}?"),
            (false, None) => u.push_str("/stream?"),
        }
        let direct = self.is_direct_stream();
        // Values are encoded: a base64 DeviceId holds `+`, `/` and `=`; commas of codec lists stay readable.
        let mut add = |k: &str, v: &dyn std::fmt::Display| _ = write!(u, "&{k}={}", percent_encoding::utf8_percent_encode(&v.to_string(), QUERY_VALUE));
        if !device_id.is_empty() {
            add("DeviceId", &device_id);
        }
        add("MediaSourceId", &source.id);
        if direct {
            add("Static", &"true");
        }
        if !self.video_codecs.is_empty() {
            add("VideoCodec", &self.video_codecs.join(","));
        }
        if !self.audio_codecs.is_empty() {
            add("AudioCodec", &self.audio_codecs.join(","));
        }
        if let Some(i) = self.audio_stream_index {
            add("AudioStreamIndex", &i);
        }
        if let Some(i) = self.subtitle_stream_index.filter(|&i| i != -1 && (self.always_burn || self.subtitle_method != "External")) {
            add("SubtitleStreamIndex", &i);
        }
        let numbers = [("VideoBitrate", self.video_bitrate), ("AudioBitrate", self.audio_bitrate), ("AudioSampleRate", self.audio_sample_rate)];
        for (k, v) in numbers.iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
            add(k, &v);
        }
        if let Some(f) = self.max_framerate {
            add("MaxFramerate", &f);
        }
        for (k, v) in [("MaxWidth", self.max_width), ("MaxHeight", self.max_height)].iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
            add(k, &v);
        }
        if hls {
            if let Some(c) = container {
                add("SegmentContainer", &c);
            }
            for (k, v) in [("SegmentLength", self.segment_length), ("MinSegments", self.min_segments)].iter().filter_map(|(k, v)| v.map(|v| (k, v))) {
                add(k, &v);
            }
        }
        add("PlaySessionId", &play_session_id);
        if !token.is_empty() {
            add("ApiKey", &token);
        }
        if !direct {
            let flags = [("RequireNonAnamorphic", self.require_non_anamorphic)];
            for (k, _) in flags.iter().filter(|(_, b)| *b) {
                add(k, &"True");
            }
            if let Some(c) = self.transcoding_max_audio_channels {
                add("TranscodingMaxAudioChannels", &c);
            }
            let flags = [("EnableSubtitlesInManifest", self.enable_subtitles_in_manifest), ("EnableMpegtsM2TsMode", self.enable_mpegts_m2ts_mode), ("EstimateContentLength", self.estimate_content_length)];
            for (k, _) in flags.iter().filter(|(_, b)| *b) {
                add(k, &"True");
            }
            if let Some(seek) = self.transcode_seek_info.as_deref().filter(|s| !s.eq_ignore_ascii_case("Auto")) {
                add("TranscodeSeekInfo", &seek);
            }
            if self.copy_timestamps {
                add("CopyTimestamps", &"True");
            }
            add("RequireAvc", &self.require_avc);
            add("EnableAudioVbrEncoding", &self.enable_audio_vbr_encoding);
        }
        if !source.e_tag.is_empty() {
            add("Tag", &source.e_tag);
        }
        if self.subtitle_stream_index.is_some() && self.subtitle_method != "External" {
            add("SubtitleMethod", &self.subtitle_method);
            if self.subtitle_method == "Embed" && !self.subtitle_codecs.is_empty() {
                add("SubtitleCodec", &self.subtitle_codecs.join(","));
            }
        }
        for (k, v) in &self.options {
            add(k, &v.replace(' ', ""));
        }
        if !direct && self.reasons != 0 {
            add("TranscodeReasons", &reasons::reason_names(self.reasons).join(","));
        }
        // 12.4 turns the first `&` after the path into `?`.
        u.replacen("?&", "?", 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::source;

    #[test]
    fn a_direct_stream_url_names_the_container_and_the_static_flag() {
        let plan = Plan { method: crate::plan::Method::DirectStream, container: Some("mkv".into()), video_codecs: vec!["h264".into()], ..Plan::default() };
        let url = plan.url(&source(Vec::new()), "item", "", "session", "");
        assert_eq!(url, "/videos/item/stream.mkv?MediaSourceId=1&Static=true&VideoCodec=h264&PlaySessionId=session");
    }

    #[test]
    fn a_url_without_a_container_is_a_plain_stream() {
        let plan = Plan::default();
        assert!(plan.url(&source(Vec::new()), "item", "", "session", "").starts_with("/videos/item/stream?"));
    }

    #[test]
    fn a_device_id_is_percent_encoded_in_the_url() {
        let plan = Plan::default();
        let url = plan.url(&source(Vec::new()), "item", "a+b/c=", "session", "");
        assert!(url.contains("DeviceId=a%2Bb%2Fc%3D&"), "{url}");
    }
}
