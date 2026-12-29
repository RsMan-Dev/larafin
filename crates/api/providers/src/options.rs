use laravel::prelude::*;
use serde::Serialize;

use larafin_configuration::ImageOption;
use larafin_db::User;
use larafin_json::Json;

use crate::defaults::{fetcher_on, image_fetcher_on};
use crate::kinds::kinds;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OptionsQuery {
    library_content_type: Option<String>,
    #[serde(default)]
    is_new_library: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Choice {
    name: &'static str,
    default_enabled: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LibraryTypeOptions {
    #[serde(rename = "Type")]
    kind: &'static str,
    metadata_fetchers: Vec<Choice>,
    image_fetchers: Vec<Choice>,
    similar_item_providers: Vec<Choice>,
    supported_image_types: &'static [&'static str],
    default_image_options: Vec<ImageOption>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct AvailableOptions {
    metadata_savers: Vec<Choice>,
    metadata_readers: Vec<Choice>,
    subtitle_fetchers: Vec<Choice>,
    lyric_fetchers: Vec<Choice>,
    media_segment_providers: Vec<Choice>,
    type_options: Vec<LibraryTypeOptions>,
}

/// The similarity providers Jellyfin lists per type: the remote one first, then the local genre and tag match.
pub(crate) fn similar_providers(kind: &str) -> Vec<Choice> {
    let remote = match kind {
        "Movie" | "Series" => Some("TheMovieDb"),
        "MusicArtist" => Some("ListenBrainz"),
        _ => None,
    };
    let local = matches!(kind, "Movie" | "Series" | "MusicArtist" | "MusicAlbum" | "Audio").then_some("Local Genre/Tag");
    remote.map(|name| Choice { name, default_enabled: false }).into_iter().chain(local.map(|name| Choice { name, default_enabled: true })).collect()
}

/// `GET /Libraries/AvailableOptions?LibraryContentType=&IsNewLibrary=`
pub async fn available_options(Authenticated(_): Authenticated<User>, Query(q): Query<OptionsQuery>) -> laravel::Result<Json<AvailableOptions>> {
    let new = q.is_new_library;
    let (kinds, local) = kinds(q.library_content_type.as_deref());
    let type_options = kinds
        .iter()
        .map(|k| LibraryTypeOptions {
            kind: k.name,
            metadata_fetchers: k.metadata.iter().map(|&name| Choice { name, default_enabled: fetcher_on(name, k.name, new) }).collect(),
            image_fetchers: k.images.iter().map(|&name| Choice { name, default_enabled: image_fetcher_on(name, k.name, new) }).collect(),
            similar_item_providers: similar_providers(k.name),
            supported_image_types: k.supported,
            default_image_options: k.defaults.iter().map(|&(kind, limit, min_width)| ImageOption { type_: Some(kind), limit: Some(limit as i32), min_width: Some(min_width as i32) }).collect(),
        })
        .collect();
    Ok(Json(AvailableOptions {
        metadata_savers: local.map(|name| Choice { name, default_enabled: !new }).into_iter().collect(),
        metadata_readers: local.map(|name| Choice { name, default_enabled: true }).into_iter().collect(),
        subtitle_fetchers: vec![],
        lyric_fetchers: vec![],
        media_segment_providers: vec![],
        type_options,
    }))
}
