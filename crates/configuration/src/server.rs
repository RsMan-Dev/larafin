use serde::Serialize;
use crate::metadata::MetadataOptions;
use crate::pairs::NameValuePair;
use crate::trickplay::TrickplayOptions;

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
pub enum ImageSavingConvention {
    Legacy,
    Compatible,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_configuration_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&ServerConfiguration::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn server_configuration_ui_culture_keeps_jellyfin_name() {
        assert_eq!(serde_json::to_string(&ServerConfiguration { ui_culture: Some("fr".into()), ..Default::default() }).unwrap(), r#"{"UICulture":"fr"}"#);
    }

    #[test]
    fn repository_info_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&RepositoryInfo::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn path_substitution_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&PathSubstitution::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn cast_receiver_application_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&CastReceiverApplication::default()).unwrap(), r#"{}"#);
    }
}
