//! The metadata and image providers a library can turn on, per item type, as Jellyfin's built-in plugins offer them.

use laravel::prelude::*;
use serde::Serialize;

use crate::jellyfin::configuration::{ImageOption, ImageType};
use crate::models::User;
use crate::policies::AdminPolicy;

const OMDB: &str = "The Open Movie Database";
const EMBEDDED: &str = "Embedded Image Extractor";
const GRABBER: &str = "Screen Grabber";
const VIDEO_IMAGES: [(ImageType, u32, u32); 7] = [(ImageType::Backdrop, 1, 1280), (ImageType::Art, 0, 0), (ImageType::Disc, 0, 0), (ImageType::Primary, 1, 0), (ImageType::Banner, 0, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0)];

/// An item type's providers: metadata fetchers, image fetchers, the image kinds they bring, the default image limits.
struct Kind {
    name: &'static str,
    metadata: &'static [&'static str],
    images: &'static [&'static str],
    supported: &'static [&'static str],
    defaults: &'static [(ImageType, u32, u32)],
}

const MOVIE: Kind = Kind { name: "Movie", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb", OMDB, EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo", "Thumb"], defaults: &VIDEO_IMAGES };
const SERIES: Kind = Kind { name: "Series", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb"], supported: &["Primary", "Backdrop", "Logo", "Thumb"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Art, 0, 0), (ImageType::Primary, 1, 0), (ImageType::Banner, 1, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0)] };
const SEASON: Kind = Kind { name: "Season", metadata: &["TheMovieDb"], images: &["TheMovieDb"], supported: &["Primary"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Primary, 1, 0), (ImageType::Banner, 0, 0), (ImageType::Thumb, 0, 0)] };
const EPISODE: Kind = Kind { name: "Episode", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb", OMDB, EMBEDDED, GRABBER], supported: &["Primary"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Primary, 1, 0)] };
const ARTIST: Kind = Kind { name: "MusicArtist", metadata: &["TheAudioDB", "MusicBrainz"], images: &["TheAudioDB"], supported: &["Primary", "Logo", "Banner", "Backdrop"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Banner, 0, 0), (ImageType::Art, 0, 0), (ImageType::Logo, 1, 0)] };
const ALBUM: Kind = Kind { name: "MusicAlbum", metadata: &["MusicBrainz", "TheAudioDB"], images: &["TheAudioDB"], supported: &["Primary", "Disc"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Disc, 0, 0)] };
const AUDIO: Kind = Kind { name: "Audio", metadata: &[], images: &["Image Extractor"], supported: &["Primary"], defaults: &[] };
const MUSIC_VIDEO: Kind = Kind { name: "MusicVideo", metadata: &[], images: &[EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo"], defaults: &VIDEO_IMAGES };
const BOX_SET: Kind = Kind { name: "BoxSet", metadata: &["TheMovieDb"], images: &["TheMovieDb"], supported: &["Primary", "Backdrop", "Thumb"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Primary, 1, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0), (ImageType::Art, 0, 0), (ImageType::Disc, 0, 0), (ImageType::Banner, 0, 0)] };
const VIDEO: Kind = Kind { name: "Video", metadata: &[], images: &[EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo"], defaults: &[] };
const PHOTO: Kind = bare("Photo");
const BOOK: Kind = bare("Book");
const PLAYLIST: Kind = bare("Playlist");
const fn bare(name: &'static str) -> Kind {
    Kind { name, metadata: &[], images: &[], supported: &[], defaults: &[] }
}

/// Jellyfin's `GetRepresentativeItemTypes`, with the local metadata format a library of that type reads and saves.
fn kinds(content: Option<&str>) -> (&'static [Kind], Option<&'static str>) {
    match content.map(str::to_lowercase).as_deref() {
        Some("movies") => (&[MOVIE], Some("Nfo")),
        Some("tvshows") => (&[SERIES, SEASON, EPISODE], Some("Nfo")),
        Some("music") => (&[ARTIST, ALBUM, AUDIO, MUSIC_VIDEO], Some("Nfo")),
        Some("musicvideos") => (&[MUSIC_VIDEO], Some("Nfo")),
        Some("homevideos" | "photos") => (&[VIDEO, PHOTO], Some("Nfo")),
        Some("boxsets") => (&[BOX_SET], Some("Emby Xml")),
        Some("books") => (&[BOOK], None),
        Some("playlists") => (&[PLAYLIST], None),
        _ => (&[SERIES, SEASON, EPISODE, MOVIE], Some("Nfo")),
    }
}

/// What a new library starts with (`IsMetadataFetcherEnabledByDefault`); an existing one has every provider on.
fn fetcher_on(name: &str, kind: &str, new: bool) -> bool {
    !new || match name {
        "TheMovieDb" => !matches!(kind, "Season" | "Episode" | "MusicVideo"),
        _ => matches!(name, "TheTVDB" | "TheAudioDB" | "MusicBrainz"),
    }
}

/// `IsImageFetcherEnabledByDefault`.
fn image_fetcher_on(name: &str, kind: &str, new: bool) -> bool {
    !new || match name {
        "TheMovieDb" => !matches!(kind, "Series" | "Season" | "Episode" | "MusicVideo"),
        _ => matches!(name, "TheTVDB" | GRABBER | "TheAudioDB" | "Image Extractor"),
    }
}

/// Whether a library's options turn `provider` on for `kind`: its type options list the enabled fetchers;
/// a type the library never configured follows the server's `MetadataOptions` (`BaseItemManager.IsMetadataFetcherEnabled`).
pub fn enabled(options: Option<&serde_json::Value>, kind: &str, provider: &str) -> bool {
    let types = options.and_then(|o| o["TypeOptions"].as_array());
    match types.into_iter().flatten().find(|t| t["Type"] == kind) {
        Some(t) => t["MetadataFetchers"].as_array().is_some_and(|f| f.iter().any(|n| n == provider)),
        None => !server_disabled(kind, provider),
    }
}

/// The server's `MetadataOptions` for `kind` turn `provider` off; without them, Jellyfin's defaults.
fn server_disabled(kind: &str, provider: &str) -> bool {
    let system = crate::jellyfin::access::saved("system");
    match system["MetadataOptions"].as_array().and_then(|all| all.iter().find(|m| m["ItemType"] == kind)) {
        Some(m) => m["DisabledMetadataFetchers"].as_array().is_some_and(|d| d.iter().any(|n| n == provider)),
        None => matches!((kind, provider), ("MusicAlbum" | "MusicArtist", "TheAudioDB") | ("MusicVideo", "The Open Movie Database")),
    }
}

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
pub struct Choice {
    name: &'static str,
    default_enabled: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LibraryTypeOptions {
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
fn similar_providers(kind: &str) -> Vec<Choice> {
    let remote = match kind {
        "Movie" | "Series" => Some("TheMovieDb"),
        "MusicArtist" => Some("ListenBrainz"),
        _ => None,
    };
    let local = matches!(kind, "Movie" | "Series" | "MusicArtist" | "MusicAlbum" | "Audio").then_some("Local Genre/Tag");
    remote.map(|name| Choice { name, default_enabled: false }).into_iter().chain(local.map(|name| Choice { name, default_enabled: true })).collect()
}

/// `GET /Libraries/AvailableOptions?LibraryContentType=&IsNewLibrary=`
pub async fn available_options(Authenticated(me): Authenticated<User>, Query(q): Query<OptionsQuery>) -> laravel::Result<Json<AvailableOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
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
