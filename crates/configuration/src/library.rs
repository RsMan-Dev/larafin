use serde::Serialize;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_path_info_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&MediaPathInfo::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn image_option_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&ImageOption::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn image_option_type_serializes_as_type() {
        assert_eq!(serde_json::to_string(&ImageOption { type_: Some(ImageType::Primary), ..Default::default() }).unwrap(), r#"{"Type":"Primary"}"#);
    }

    #[test]
    fn type_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&TypeOptions::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn library_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&LibraryOptions::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn library_options_lufs_scan_keeps_jellyfin_name() {
        assert_eq!(serde_json::to_string(&LibraryOptions { enable_lufs_scan: Some(true), ..Default::default() }).unwrap(), r#"{"EnableLUFSScan":true}"#);
    }
}
