//! Jellyfin's `MediaStream` as a client reads it: one track of a file, with the labels clients show for it.

use serde::Serialize;

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaStreamJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
    pub is_hearing_impaired: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uploaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub average_frame_rate: Option<f64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub real_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_primaries: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_space: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_transfer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ref_frames: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_base: Option<String>,
    pub is_interlaced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "IsAVC", skip_serializing_if = "Option::is_none")]
    pub is_avc: Option<bool>,
    pub display_title: String,
    pub is_text_subtitle_stream: bool,
    pub supports_external_stream: bool,
    pub video_range: &'static str,
    pub video_range_type: &'static str,
    pub audio_spatial_format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_anamorphic: Option<bool>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub reference_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_default: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_external: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_hearing_impaired: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_forced: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_undefined: Option<&'static str>,
    /// No track is stored as the original one, so this is always false.
    pub is_original: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_original: Option<String>,
    /// Set by playback: how a client gets the track (External, Encode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_external_url: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_major: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_profile: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_level: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpu_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub el_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bl_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_bl_signal_compatibility_id: Option<i64>,
    #[serde(rename = "Hdr10PlusPresentFlag", skip_serializing_if = "Option::is_none")]
    pub hdr10_plus_present_flag: Option<bool>,
    /// Set for the subtitle tracks the user's mode allows, as Jellyfin's SetSubtitleStreamScores.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
}

/// Jellyfin stores these ratings as float32, so 7.272 is sent as 7.272 and not as its f64 widening. Used by the models'
/// wire format too, so a rating reads the same wherever it is written.
pub fn opt_f32<S: serde::Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => serializer.serialize_f32(*v as f32),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::stream;

    #[test]
    fn a_track_serializes_in_jellyfin_order_with_unset_fields_omitted() {
        let mut track = stream("Video", Some(51.0), true, "HDR10");
        track.average_frame_rate = Some(23.976);
        track.is_avc = Some(true);
        let json = serde_json::to_string(&track).unwrap();
        assert_eq!(
            json,
            r#"{"Type":"Video","Codec":"h264","IsDefault":false,"IsForced":false,"IsExternal":false,"IsHearingImpaired":false,"AverageFrameRate":23.976,"Level":51.0,"IsInterlaced":true,"IsAVC":true,"DisplayTitle":"","IsTextSubtitleStream":false,"SupportsExternalStream":false,"VideoRange":"","VideoRangeType":"HDR10","AudioSpatialFormat":"","IsOriginal":false}"#
        );
    }

    #[test]
    fn a_frame_rate_is_sent_as_the_float32_jellyfin_stores() {
        let mut track = stream("Video", None, false, "SDR");
        track.reference_frame_rate = Some(0.1);
        let json = serde_json::to_string(&track).unwrap();
        assert!(json.contains(r#""ReferenceFrameRate":0.1,"#), "{json}");
    }

    #[test]
    fn an_unset_frame_rate_is_left_out() {
        let json = serde_json::to_string(&stream("Audio", None, false, "Unknown")).unwrap();
        assert!(!json.contains("AverageFrameRate"), "{json}");
    }
}
