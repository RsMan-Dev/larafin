use serde::Serialize;
use crate::pairs::NameValuePair;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuner_host_info_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&TunerHostInfo::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn tuner_host_info_hw_transcoding_keeps_jellyfin_name() {
        assert_eq!(serde_json::to_string(&TunerHostInfo { allow_hw_transcoding: Some(true), ..Default::default() }).unwrap(), r#"{"AllowHWTranscoding":true}"#);
    }

    #[test]
    fn listings_provider_info_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&ListingsProviderInfo::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn live_tv_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&LiveTvOptions::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn live_tv_options_save_recording_nfo_keeps_jellyfin_name() {
        assert_eq!(serde_json::to_string(&LiveTvOptions { save_recording_nfo: Some(true), ..Default::default() }).unwrap(), r#"{"SaveRecordingNFO":true}"#);
    }
}
