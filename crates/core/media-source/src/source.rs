//! The `MediaSource` of a file: its container, size, timing and tracks, as Jellyfin lists them.

use std::collections::HashMap;

use serde::Serialize;

use crate::stream::MediaStreamJson;

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSourceJson {
    pub protocol: &'static str,
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: &'static str,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub name: String,
    pub is_remote: bool,
    /// The file on the server, which Jellyfin shows administrators only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub run_time_ticks: Option<i64>,
    pub supports_direct_play: bool,
    pub supports_direct_stream: bool,
    pub supports_transcoding: bool,
    pub video_type: &'static str,
    pub transcoding_sub_protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<i64>,
    pub e_tag: String,
    pub gen_pts_input: bool,
    pub has_segments: bool,
    pub ignore_dts: bool,
    pub ignore_index: bool,
    pub is_infinite_stream: bool,
    pub read_at_native_framerate: bool,
    pub requires_closing: bool,
    pub requires_looping: bool,
    pub requires_opening: bool,
    pub supports_probing: bool,
    pub use_most_compatible_transcoding_profile: bool,
    pub default_audio_stream_index: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_subtitle_stream_index: Option<i64>,
    pub media_streams: Vec<MediaStreamJson>,
    pub media_attachments: Vec<MediaAttachmentJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_http_headers: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_container: Option<String>,
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaAttachmentJson {
    pub index: Option<i64>,
    pub codec: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub delivery_url: String,
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{source, stream};

    #[test]
    fn a_source_serializes_in_jellyfin_order_with_unset_fields_omitted() {
        let json = serde_json::to_string(&source(vec![stream("Audio", None, false, "Unknown")])).unwrap();
        assert_eq!(
            json,
            r#"{"Protocol":"File","Id":"1","Type":"Default","Container":"mkv","Size":null,"Name":"","IsRemote":false,"RunTimeTicks":null,"SupportsDirectPlay":true,"SupportsDirectStream":true,"SupportsTranscoding":true,"VideoType":"VideoFile","TranscodingSubProtocol":"http","ETag":"","GenPtsInput":false,"HasSegments":false,"IgnoreDts":false,"IgnoreIndex":false,"IsInfiniteStream":false,"ReadAtNativeFramerate":false,"RequiresClosing":false,"RequiresLooping":false,"RequiresOpening":false,"SupportsProbing":false,"UseMostCompatibleTranscodingProfile":false,"DefaultAudioStreamIndex":0,"DefaultSubtitleStreamIndex":-1,"MediaStreams":[{"Type":"Audio","Codec":"h264","IsDefault":false,"IsForced":false,"IsExternal":false,"IsHearingImpaired":false,"IsInterlaced":false,"IsAVC":true,"DisplayTitle":"","IsTextSubtitleStream":false,"SupportsExternalStream":false,"VideoRange":"","VideoRangeType":"Unknown","AudioSpatialFormat":"","IsOriginal":false}],"MediaAttachments":[]}"#
        );
    }

    #[test]
    fn a_path_is_left_out_unless_the_administrator_sees_it() {
        let mut media = source(Vec::new());
        assert!(!serde_json::to_string(&media).unwrap().contains("\"Path\""));
        media.path = Some("/films/a.mkv".into());
        assert!(serde_json::to_string(&media).unwrap().contains(r#""Path":"/films/a.mkv""#));
    }
}
