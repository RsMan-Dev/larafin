//! Jellyfin's configuration objects, typed so the spec and its clients know every field.
//! Generated from Jellyfin 10.11's OpenAPI schemas; every field is optional, as a client may send part of one, and one left out is not written.
#![allow(non_camel_case_types)] // Jellyfin names some enum values in lower case (`none`, `vaapi`).

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ImageSavingConvention {
    Legacy,
    Compatible,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MetadataOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_metadata_savers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_metadata_reader_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_metadata_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_image_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_fetcher_order: Option<Vec<String>>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameValuePair {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RepositoryInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PathSubstitution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ImageResolution {
    MatchSource,
    P144,
    P240,
    P360,
    P480,
    P720,
    P1080,
    P1440,
    P2160,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CastReceiverApplication {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TrickplayScanBehavior {
    Blocking,
    NonBlocking,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ProcessPriorityClass {
    Normal,
    Idle,
    High,
    RealTime,
    BelowNormal,
    AboveNormal,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TrickplayOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_hw_acceleration: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_hw_encoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_key_frame_only_extraction: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_behavior: Option<TrickplayScanBehavior>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_priority: Option<ProcessPriorityClass>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_resolutions: Option<Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qscale: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jpeg_quality: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_threads: Option<i32>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct ServerConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_file_retention_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_startup_wizard_completed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_version_str: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_metrics: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_normalized_item_by_name_ids: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_port_authorized: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_connect_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_case_sensitive_item_ids: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_live_tv_channel_user_data_name: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_metadata_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_replace_characters: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_remove_characters: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_remove_words: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_resume_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_resume_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_resume_duration_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_audiobook_resume: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_audiobook_resume: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inactive_session_threshold: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_monitor_delay: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_update_duration: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_size: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_saving_convention: Option<ImageSavingConvention>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_options: Option<Vec<MetadataOptions>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_deserialization_for_basic_types: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    #[serde(rename = "UICulture", skip_serializing_if = "Option::is_none")]
    pub ui_culture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_metadata_hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_types: Option<Vec<NameValuePair>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_client_bitrate_limit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_folder_view: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_grouping_movies_into_collections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_grouping_shows_into_collections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_specials_within_seasons: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codecs_used: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_repositories: Option<Vec<RepositoryInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_external_content_in_suggestions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_extraction_timeout_ms: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_substitutions: Option<Vec<PathSubstitution>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_slow_response_warning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slow_response_threshold_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cors_hosts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_log_retention_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_scan_fanout_concurrency: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_metadata_refresh_concurrency: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_client_log_upload: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dummy_chapter_duration: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter_image_resolution: Option<ImageResolution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_image_encoding_limit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_receiver_applications: Option<Vec<CastReceiverApplication>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay_options: Option<TrickplayOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_legacy_authorization: Option<bool>,
}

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
    #[serde(skip_serializing_if = "Option::is_none")]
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

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct NetworkConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_https: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_https: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_http_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_https_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_http_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_https_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_discovery: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_u_pn_p: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_i_pv4: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_i_pv6: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_remote_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_network_subnets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_network_addresses: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_proxies: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_virtual_interfaces: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub virtual_interface_names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_published_server_uri_by_request: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_server_uri_by_subnet: Option<Vec<String>>,
    #[serde(rename = "RemoteIPFilter", skip_serializing_if = "Option::is_none")]
    pub remote_ip_filter: Option<Vec<String>>,
    #[serde(rename = "IsRemoteIPFilterBlacklist", skip_serializing_if = "Option::is_none")]
    pub is_remote_ip_filter_blacklist: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MetadataConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_file_creation_time_for_date_added: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct XbmcMetadataOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_date_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_image_paths_in_nfo: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_path_substitution: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_extra_thumbs_duplication: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct TunerHostInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friendly_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_favorites_only: Option<bool>,
    #[serde(rename = "AllowHWTranscoding", skip_serializing_if = "Option::is_none")]
    pub allow_hw_transcoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_fmp4_transcoding_container: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_stream_sharing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_max_streaming_bitrate: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_stream_looping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuner_count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_dts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at_native_framerate: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct ListingsProviderInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listings_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zip_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled_tuners: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_all_tuners: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news_categories: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sports_categories: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kids_categories: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movie_categories: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_mappings: Option<Vec<NameValuePair>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movie_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct LiveTvOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guide_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movie_recording_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_recording_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_recording_subfolders: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_original_audio_with_encoded_recordings: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuner_hosts: Option<Vec<TunerHostInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing_providers: Option<Vec<ListingsProviderInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_padding_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_padding_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_locations_created: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_post_processor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_post_processor_arguments: Option<String>,
    #[serde(rename = "SaveRecordingNFO", skip_serializing_if = "Option::is_none")]
    pub save_recording_nfo: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_recording_images: Option<bool>,
}

/// The stored `branding` section, as Jellyfin's `GetNamedConfiguration` returns it: the DTO and the splash screen file.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BrandingOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_disclaimer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splashscreen_enabled: Option<bool>,
    pub splashscreen_location: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BrandingOptionsDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_disclaimer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splashscreen_enabled: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaPathInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum EmbeddedSubtitleOptions {
    AllowAll,
    AllowText,
    AllowImage,
    AllowNone,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ImageType {
    Primary,
    Art,
    Backdrop,
    Banner,
    Logo,
    Thumb,
    Disc,
    Box,
    Screenshot,
    Menu,
    Chapter,
    BoxRear,
    Profile,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ImageOption {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_: Option<ImageType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<i32>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TypeOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_options: Option<Vec<ImageOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similar_item_providers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similar_item_provider_order: Option<Vec<String>>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct LibraryOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_photos: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_realtime_monitor: Option<bool>,
    #[serde(rename = "EnableLUFSScan", skip_serializing_if = "Option::is_none")]
    pub enable_lufs_scan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_chapter_image_extraction: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extract_chapter_images_during_library_scan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_trickplay_image_extraction: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extract_trickplay_images_during_library_scan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_infos: Option<Vec<MediaPathInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_local_metadata: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_internet_providers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_automatic_series_grouping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_embedded_titles: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_embedded_extras_titles: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_embedded_episode_infos: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_refresh_interval_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_metadata_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_zero_display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_savers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_local_metadata_readers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_metadata_reader_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_subtitle_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_media_segment_providers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_segment_provider_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_subtitles_if_embedded_subtitles_present: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_subtitles_if_audio_track_matches: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_download_languages: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_perfect_subtitle_match: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_subtitles_with_media: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_lyrics_with_media: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_trickplay_with_media: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_lyric_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyric_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefer_nonstandard_artists_tag: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_custom_tag_delimiters: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_tag_delimiters: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delimiter_whitelist: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatically_add_to_collection: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_embedded_subtitles: Option<EmbeddedSubtitleOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_options: Option<Vec<TypeOptions>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ScrollDirection {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum SortOrder {
    Ascending,
    Descending,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct DisplayPreferencesDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_indexing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_prefs: Option<std::collections::BTreeMap<String, Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_direction: Option<ScrollDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_backdrop: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_sorting: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<SortOrder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_sidebar: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct NameGuidPair {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}
