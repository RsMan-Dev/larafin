#![allow(non_camel_case_types)] // Jellyfin names some enum values in lower case (`none`, `vaapi`).

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum DownMixStereoAlgorithms {
    None,
    Dave750,
    NightmodeDialogue,
    Rfc7845,
    Ac4,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum HardwareAccelerationType {
    none,
    amf,
    qsv,
    nvenc,
    v4l2m2m,
    vaapi,
    videotoolbox,
    rkmpp,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TonemappingAlgorithm {
    none,
    clip,
    linear,
    gamma,
    reinhard,
    hable,
    mobius,
    bt2390,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TonemappingMode {
    auto,
    max,
    rgb,
    lum,
    itp,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TonemappingRange {
    auto,
    tv,
    pc,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum EncoderPreset {
    auto,
    placebo,
    veryslow,
    slower,
    slow,
    medium,
    fast,
    faster,
    veryfast,
    superfast,
    ultrafast,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum DeinterlaceMethod {
    yadif,
    bwdif,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum HlsAudioSeekStrategy {
    TrimCopiedAudio,
    TranscodeAudio,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct EncodingOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding_thread_count: Option<i32>,
    pub transcoding_temp_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_font_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_fallback_font: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_audio_vbr: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down_mix_audio_boost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down_mix_stereo_algorithm: Option<DownMixStereoAlgorithms>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_muxing_queue_size: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_throttling: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub throttle_delay_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_segment_deletion: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_keep_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardware_acceleration_type: Option<HardwareAccelerationType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_app_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_app_path_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vaapi_device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qsv_device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_tonemapping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_vpp_tonemapping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_video_toolbox_tonemapping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_algorithm: Option<TonemappingAlgorithm>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_mode: Option<TonemappingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_range: Option<TonemappingRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_desat: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_peak: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tonemapping_param: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vpp_tonemapping_brightness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vpp_tonemapping_contrast: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h264_crf: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h265_crf: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_preset: Option<EncoderPreset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deinterlace_double_rate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deinterlace_method: Option<DeinterlaceMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_decoding_color_depth10_hevc: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_decoding_color_depth10_vp9: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_decoding_color_depth10_hevc_rext: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_decoding_color_depth12_hevc_rext: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_enhanced_nvdec_decoder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefer_system_native_hw_decoder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_intel_low_power_h264_hw_encoder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_intel_low_power_hevc_hw_encoder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_hardware_encoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_hevc_encoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_av1_encoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_subtitle_extraction: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_extraction_timeout_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardware_decoding_codecs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_on_demand_metadata_based_keyframe_extraction_for_extensions: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hls_audio_seek_strategy: Option<HlsAudioSeekStrategy>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_options_default_serializes_only_the_unskipped_field() {
        assert_eq!(serde_json::to_string(&EncodingOptions::default()).unwrap(), r#"{"TranscodingTempPath":null}"#);
    }

    #[test]
    fn encoding_options_hardware_acceleration_serializes_lowercase_name() {
        assert_eq!(serde_json::to_string(&EncodingOptions { hardware_acceleration_type: Some(HardwareAccelerationType::vaapi), ..Default::default() }).unwrap(), r#"{"TranscodingTempPath":null,"HardwareAccelerationType":"vaapi"}"#);
    }
}
