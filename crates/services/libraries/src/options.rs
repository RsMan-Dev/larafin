//! A library's options as Jellyfin reports them: its defaults, what the client sent, and the paths and type lists it shows.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use larafin_configuration::LibraryOptions;
use larafin_db::Library;

/// A library's options as Jellyfin reports them: its defaults, then what the client sent, its paths and type lists.
pub fn reported(l: &Library, locations: &[String]) -> laravel::Result<LibraryOptions> {
    // Value: the library options are the client's free-form document, kept as sent.
    let mut options = defaults();
    if let (Some(all), Some(Value::Object(sent))) = (options.as_object_mut(), l.options.clone()) { all.extend(sent); }
    // Jellyfin writes JSON with WhenWritingNull: absent options are omitted, not null.
    if let Some(all) = options.as_object_mut() { all.retain(|_, v| !v.is_null()); }
    let path_infos: Vec<ShownPath> = locations.iter().map(|p| ShownPath { path: p.clone() }).collect();
    options["PathInfos"] = serde_json::to_value(path_infos)?;
    // shortcut: only the entries the client sent get the TypeOptions() default lists, not one per content type, upgrade when types are modelled
    let type_options: Option<Vec<TypeOption>> = serde_json::from_value(options["TypeOptions"].take())?;
    options["TypeOptions"] = serde_json::to_value(type_options.unwrap_or_default())?;
    Ok(serde_json::from_value(options)?)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct ShownPath {
    path: String,
}

fn or_empty<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

/// A `TypeOptions` entry: the fetcher lists are empty when the client sent none or null; other keys pass through.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TypeOption {
    #[serde(default, deserialize_with = "or_empty")]
    metadata_fetchers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    metadata_fetcher_order: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_fetchers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_fetcher_order: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_options: Vec<Value>,
    #[serde(default, deserialize_with = "or_empty")]
    similar_item_providers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    similar_item_provider_order: Vec<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// Jellyfin's `LibraryOptions` constructor: what a library reports for every key the client never sent.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Defaults {
    enabled: bool,
    enable_photos: bool,
    enable_realtime_monitor: bool,
    #[serde(rename = "EnableLUFSScan")]
    enable_lufs_scan: bool,
    enable_chapter_image_extraction: bool,
    extract_chapter_images_during_library_scan: bool,
    enable_trickplay_image_extraction: bool,
    extract_trickplay_images_during_library_scan: bool,
    save_local_metadata: bool,
    enable_internet_providers: bool,
    enable_automatic_series_grouping: bool,
    enable_embedded_titles: bool,
    enable_embedded_extras_titles: bool,
    enable_embedded_episode_infos: bool,
    automatic_refresh_interval_days: i32,
    preferred_metadata_language: Option<String>,
    metadata_country_code: Option<String>,
    season_zero_display_name: &'static str,
    metadata_savers: Option<Vec<String>>,
    disabled_local_metadata_readers: [&'static str; 0],
    local_metadata_reader_order: Option<Vec<String>>,
    disabled_subtitle_fetchers: [&'static str; 0],
    subtitle_fetcher_order: [&'static str; 0],
    disabled_media_segment_providers: [&'static str; 0],
    media_segment_provider_order: [&'static str; 0],
    skip_subtitles_if_embedded_subtitles_present: bool,
    skip_subtitles_if_audio_track_matches: bool,
    subtitle_download_languages: Option<Vec<String>>,
    require_perfect_subtitle_match: bool,
    save_subtitles_with_media: bool,
    save_lyrics_with_media: bool,
    save_trickplay_with_media: bool,
    disabled_lyric_fetchers: [&'static str; 0],
    lyric_fetcher_order: [&'static str; 0],
    prefer_nonstandard_artists_tag: bool,
    use_custom_tag_delimiters: bool,
    custom_tag_delimiters: [&'static str; 4],
    delimiter_whitelist: [&'static str; 0],
    automatically_add_to_collection: bool,
    allow_embedded_subtitles: &'static str,
}

fn defaults() -> Value {
    serde_json::to_value(Defaults {
        enabled: true, enable_photos: true, enable_realtime_monitor: false, enable_lufs_scan: false, enable_chapter_image_extraction: false,
        extract_chapter_images_during_library_scan: false, enable_trickplay_image_extraction: false, extract_trickplay_images_during_library_scan: false,
        save_local_metadata: false, enable_internet_providers: false, enable_automatic_series_grouping: true, enable_embedded_titles: false,
        enable_embedded_extras_titles: false, enable_embedded_episode_infos: false, automatic_refresh_interval_days: 0, preferred_metadata_language: None,
        metadata_country_code: None, season_zero_display_name: "Specials", metadata_savers: None, disabled_local_metadata_readers: [], local_metadata_reader_order: None,
        disabled_subtitle_fetchers: [], subtitle_fetcher_order: [], disabled_media_segment_providers: [], media_segment_provider_order: [],
        skip_subtitles_if_embedded_subtitles_present: false, skip_subtitles_if_audio_track_matches: true, subtitle_download_languages: None,
        require_perfect_subtitle_match: true, save_subtitles_with_media: true, save_lyrics_with_media: false, save_trickplay_with_media: false,
        disabled_lyric_fetchers: [], lyric_fetcher_order: [], prefer_nonstandard_artists_tag: false, use_custom_tag_delimiters: false,
        custom_tag_delimiters: ["/", "|", ";", "\\"], delimiter_whitelist: [], automatically_add_to_collection: false, allow_embedded_subtitles: "AllowAll",
    })
    .unwrap_or_default()
}
