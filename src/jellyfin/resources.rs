//! Jellyfin's shapes for our models: the keys are written in PascalCase here.

use std::collections::{BTreeMap, HashMap};

use laravel::db;
use laravel::time::ToSpan;
use laravel::str::Uuid;
use serde::{Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::api::trickplay::TrickplayInfo;
use crate::jellyfin::shape::Shape;
pub use crate::jellyfin::media_stream::MediaStreamResource;
pub(crate) use crate::jellyfin::media_stream::LANGUAGES;
use crate::models::{Image, Item, ItemPerson, Media, MediaStream, Person, User, UserConfiguration, UserItem, UserPolicy};

pub const TICKS: i64 = 10_000_000;
pub(crate) const TEXT_SUBTITLE_CODECS: [&str; 7] = ["subrip", "srt", "ass", "ssa", "webvtt", "vtt", "mov_text"];

/// Jellyfin sends ids with or without dashes, in any case.
pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

/// Jellyfin writes ids without dashes.
pub fn id<S: Serializer>(id: &Uuid, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&id.simple())
}

fn opt_id<S: Serializer>(id: &Option<Uuid>, serializer: S) -> Result<S::Ok, S::Error> {
    match id {
        Some(id) => serializer.collect_str(&id.simple()),
        None => serializer.serialize_none(),
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalUrl {
    pub name: &'static str,
    pub url: String,
}

/// The IMDb and TMDB pages Jellyfin links for an item's own provider ids (seasons and episodes need their series, left out).
fn external_urls(item: &Item) -> Vec<ExternalUrl> {
    let ids = item.provider_ids.as_deref();
    let id = |key: &str| ids.and_then(|ids| ids.get(key));
    let imdb = id("Imdb").filter(|_| item.kind != "Season").map(|i| ExternalUrl { name: "IMDb", url: format!("https://www.imdb.com/title/{i}") });
    let tmdb = match item.kind.as_str() {
        "Movie" => Some("movie"),
        "Series" => Some("tv"),
        "BoxSet" => Some("collection"),
        _ => None,
    };
    let tmdb = tmdb.zip(id("Tmdb")).map(|(path, i)| ExternalUrl { name: "TMDB", url: format!("https://www.themoviedb.org/{path}/{i}") });
    imdb.into_iter().chain(tmdb).collect()
}

/// Jellyfin stores these ratings as float32, so 7.272 is sent as 7.272 and not as its f64 widening.
pub(crate) fn opt_f32<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => serializer.serialize_f32(*v as f32),
        None => serializer.serialize_none(),
    }
}

/// The runtime in ticks: the probe's exact duration while it still rounds to the stored seconds (an NFO runtime wins), else whole seconds.
pub fn run_time_ticks(item: &Item) -> Option<i64> {
    item.runtime_seconds.map(|s| exact_ticks(item.media.as_deref().and_then(|m| m.duration_ticks), s))
}

fn exact_ticks(exact: Option<i64>, seconds: i32) -> i64 {
    exact.filter(|t| (t - ticks(seconds)).abs() <= TICKS / 2).unwrap_or_else(|| ticks(seconds))
}

pub fn ticks(seconds: impl Into<i64>) -> i64 {
    seconds.into() * TICKS
}

/// The server's UI culture (`UICulture` in its system settings), which names the languages of the tracks.
pub const CULTURE_KEY: &str = "jellyfin:culture";

/// The request's first `Accept-Language` tag, like Jellyfin 12's request localization, else the server's culture.
pub async fn culture(request: &laravel::prelude::Request) -> laravel::Result<String> {
    let asked = request.header("accept-language").and_then(|h| h.split([',', ';']).next()).map(str::trim).filter(|t| !t.is_empty() && *t != "*");
    match asked {
        Some(tag) => Ok(tag.to_owned()),
        None => server_culture().await,
    }
}

/// Kept in process memory until the system section is saved: item details and playback ask for it on every request.
pub async fn server_culture() -> laravel::Result<String> {
    laravel::cache::store("memory")?
        .remember(CULTURE_KEY, 1.days(), || async {
            let system = dashboard::section("system", laravel::config().section::<Server>()).await?;
            Ok(system["UICulture"].as_str().unwrap_or("en-US").to_owned())
        })
        .await
}

/// Changes when the file changes, so clients can cache images by it. The key is the JSON text of its fields, as it was hashed before.
pub fn image_tag(image: &Image) -> String {
    let mut key = Vec::with_capacity(image.disk.len() + image.path.len() + 24);
    // Writing two strings and a number into a Vec cannot fail.
    let _ = serde_json::to_writer(&mut key, &image.disk).and(serde_json::to_writer(&mut key, &image.path)).and(serde_json::to_writer(&mut key, &image.modified));
    hex::encode(&Sha256::digest(key)[..16])
}

pub fn image<'a>(item: &'a Item, kind: &str, index: usize) -> Option<&'a Image> {
    images(item).iter().filter(|i| i.kind == kind).nth(index)
}

fn image_in<'a>(images: &'a Option<db::Json<Vec<Image>>>, kind: &str) -> Option<&'a Image> {
    images.as_ref()?.iter().find(|i| i.kind == kind)
}

fn images(item: &Item) -> &[Image] {
    item.images.as_deref().map_or(&[], Vec::as_slice)
}

/// The image tags a listed item takes from its series or album, computed once per parent rather than once per item.
pub struct ParentTags {
    backdrops: Vec<String>,
    logo: Option<String>,
    thumb: Option<String>,
    primary: Option<String>,
}

pub fn parent_tags(parent: &Item, shape: &Shape) -> ParentTags {
    let shown = |kind: &str| shape.image_limit(kind) > 0;
    ParentTags {
        backdrops: images(parent).iter().filter(|i| i.kind == "Backdrop").take(shape.image_limit("Backdrop")).map(image_tag).collect(),
        logo: shown("Logo").then(|| image(parent, "Logo", 0)).flatten().map(image_tag),
        thumb: shown("Thumb").then(|| image(parent, "Thumb", 0)).flatten().map(image_tag),
        primary: shown("Primary").then(|| image(parent, "Primary", 0)).flatten().map(image_tag),
    }
}

/// A dashboard section or a user's image kept as JSON, read as an image; an empty section holds none.
pub fn as_image(value: &Value) -> Option<Image> {
    serde_json::from_value(value.clone()).ok()
}

/// An artist's name, with the id of its music artist item when the library has one.
#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ArtistRef {
    pub name: String,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemResource {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub server_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    pub channel_id: Option<String>,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub is_folder: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taglines: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_time_ticks: Option<i64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub community_rating: Option<f64>,
    /// Episodes and seasons take their show's, as Jellyfin does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_language: Option<String>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub normalization_gain: Option<f64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub album_normalization_gain: Option<f64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub critic_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_rating: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studios: Option<Vec<NameId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_ids: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_last_media_added: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_type: Option<String>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub series_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_studio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_primary_image_tag: Option<String>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub season_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_name: Option<String>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub parent_backdrop_item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_backdrop_image_tags: Option<Vec<String>>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub parent_logo_item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_logo_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_subtitles: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_count: Option<u64>,
    /// Jellyfin gives a series its air days, an empty list when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub air_days: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recursive_item_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people: Option<Vec<PersonRef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_tags: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backdrop_image_tags: Option<Vec<String>>,
    pub image_blur_hashes: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay: Option<HashMap<String, HashMap<String, TrickplayInfo>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_aspect_ratio: Option<f64>,
    pub location_type: &'static str,
    pub media_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_data: Option<UserDataResource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre_items: Option<Vec<NameId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(rename = "IsHD", skip_serializing_if = "Option::is_none")]
    pub is_hd: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_delete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_sources: Option<Vec<MediaSourceResource>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_streams: Option<Vec<MediaStreamResource>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapters: Option<Vec<ChapterResource>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_download: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_access: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_preferences_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_media_source_display: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_data: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_trailer_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_feature_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_fields: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_urls: Option<Vec<ExternalUrl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_trailers: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_locations: Option<[&'static str; 0]>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub parent_thumb_item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_thumb_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artist_items: Vec<ArtistRef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub album_artists: Vec<ArtistRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub album_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_primary_image_tag: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameId {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PersonRef {
    pub name: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_tag: Option<String>,
}

fn artist_names(item: &Item) -> &[String] {
    item.artists.as_deref().map_or(&[], Vec::as_slice)
}

fn artist_refs(names: &[String], artists: &HashMap<String, Uuid>) -> Vec<ArtistRef> {
    names.iter().map(|name| ArtistRef { name: name.clone(), id: artists.get(name).copied() }).collect()
}

impl ItemResource {
    /// `related` holds the series, seasons and albums listed with them, `artists` their artists' ids; `shape` the properties filled.
    pub fn new(item: &Item, user_data: Option<&UserItem>, related: &HashMap<Uuid, Item>, tags: &HashMap<Uuid, ParentTags>, artists: &HashMap<String, Uuid>, child_count: Option<u64>, server_id: &str, shape: &Shape) -> Self {
        let series = item.series_id.and_then(|id| related.get(&id));
        let series_tags = item.series_id.and_then(|id| tags.get(&id));
        let season = item.parent_id.filter(|_| item.kind == "Episode").and_then(|id| related.get(&id));
        let album = item.parent_id.filter(|_| item.kind == "Audio").and_then(|id| related.get(&id));
        let album_tags = item.parent_id.filter(|_| item.kind == "Audio").and_then(|id| tags.get(&id));
        // A track's album artists are its album's; an album's are its own.
        let album_source = if item.kind == "Audio" { album } else { Some(item) };
        // The media JSON is read only for fields lists do not ask for: lists use the item's own columns.
        let media = ["Width", "Height", "IsHD", "Trickplay"].iter().any(|f| shape.has(f)).then(|| item.media.as_deref()).flatten();
        let shown = |kind: &str| shape.image_limit(kind) > 0;
        let backdrops = shape.image_limit("Backdrop");
        let parent_backdrops: &[String] = series_tags.map_or(&[], |t| t.backdrops.as_slice());
        let parent_logo = series_tags.and_then(|t| t.logo.clone());
        let parent_thumb = series_tags.and_then(|t| t.thumb.clone());
        let video = media.and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
        let (mut image_tags, mut backdrop_image_tags) = (BTreeMap::new(), Vec::new());
        let mut blur_hashes: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for image in images(item) {
            let kind = image.kind.as_str();
            if shape.image_limit(kind) == 0 || (kind == "Backdrop" && backdrop_image_tags.len() >= backdrops) {
                continue;
            }
            let tag = image_tag(image);
            if let Some(hash) = &image.blurhash {
                blur_hashes.entry(kind.to_owned()).or_default().insert(tag.clone(), hash.clone());
            }
            if kind == "Backdrop" {
                backdrop_image_tags.push(tag);
            } else {
                image_tags.entry(kind.to_owned()).or_insert(tag);
            }
        }
        let playable = matches!(item.kind.as_str(), "Movie" | "Episode" | "Audio" | "Video" | "Trailer");
        let media_type = match item.kind.as_str() {
            "Audio" => "Audio",
            "Movie" | "Episode" | "Video" | "Trailer" => "Video",
            _ => "Unknown",
        };
        let parent_backdrop_item_id = series.filter(|_| !parent_backdrops.is_empty()).map(|s| s.id);
        let parent_logo_item_id = series.filter(|_| parent_logo.is_some()).map(|s| s.id);
        let parent_thumb_item_id = series.filter(|_| parent_thumb.is_some()).map(|s| s.id);
        Self {
            id: item.id,
            server_id: server_id.to_owned(),
            etag: shape.has("Etag").then(|| crate::jellyfin::name_id::etag(&item.updated_at.to_string())),
            channel_id: None,
            name: item.name.clone(),
            sort_name: shape.has("SortName").then(|| item.sort_name.clone()),
            original_title: shape.has("OriginalTitle").then(|| item.original_title.clone()).flatten(),
            kind: item.kind.clone(),
            is_folder: !playable,
            overview: shape.has("Overview").then(|| item.overview.clone()).flatten(),
            taglines: shape.has("Taglines").then(|| item.tagline.clone().into_iter().collect()),
            production_year: item.year,
            premiere_date: item.premiere_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            end_date: item.end_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            index_number: item.index_number,
            parent_index_number: item.parent_index_number,
            run_time_ticks: run_time_ticks(item),
            community_rating: item.community_rating,
            original_language: match item.kind.as_str() { "Episode" | "Season" => series.and_then(|s| s.original_language.clone()), _ => item.original_language.clone() },
            normalization_gain: item.normalization_gain,
            album_normalization_gain: album.and_then(|a| a.normalization_gain),
            critic_rating: item.critic_rating,
            official_rating: item.official_rating.clone(),
            genres: shape.has("Genres").then(|| item.genres.try_loaded().into_iter().flatten().map(|g| g.name.clone()).collect()),
            tags: shape.has("Tags").then(|| item.tags.as_deref().cloned().unwrap_or_default()),
            studios: shape.has("Studios").then(|| item.studios.iter().flat_map(|s| s.iter()).map(|name| NameId { name: name.clone(), id: studio_id(name) }).collect()),
            provider_ids: shape.has("ProviderIds").then(|| item.provider_ids.as_deref().cloned().unwrap_or_default()),
            date_created: shape.has("DateCreated").then(|| item.created_at.to_string()),
            date_last_media_added: None,
            extra_type: item.extra_type.clone(),
            parent_id: item.parent_id.or(item.library_id).filter(|_| shape.has("ParentId")),
            series_id: item.series_id,
            series_name: series.map(|s| s.name.clone()),
            series_studio: series.filter(|_| shape.has("SeriesStudio")).map(|s| s.studios.iter().flat_map(|v| v.iter()).next().cloned().unwrap_or_default()),
            series_primary_image_tag: series_tags.and_then(|t| t.primary.clone()),
            season_id: season.map(|s| s.id),
            season_name: season.map(|s| s.name.clone()),
            parent_backdrop_item_id,
            parent_backdrop_image_tags: (!parent_backdrops.is_empty()).then(|| parent_backdrops.to_vec()),
            parent_logo_item_id,
            parent_logo_image_tag: parent_logo,
            container: item.container.clone(),
            has_subtitles: item.has_subtitles,
            video_type: (media_type == "Video").then_some("VideoFile"),
            child_count,
            air_days: (item.kind == "Series").then(Vec::new),
            recursive_item_count: None,
            people: shape.has("People").then(|| people(item, shown("Primary"))),
            image_tags: shape.images().then_some(image_tags),
            backdrop_image_tags: (backdrops > 0).then_some(backdrop_image_tags),
            image_blur_hashes: blur_hashes,
            trickplay: shape.has("Trickplay").then(|| crate::jellyfin::api::trickplay::info(item.id, media.and_then(|m| m.trickplay.as_ref())).or_else(|| (playable && item.kind != "Audio").then(HashMap::new))).flatten(),
            primary_image_aspect_ratio: shape.has("PrimaryImageAspectRatio").then(|| image(item, "Primary", 0).and_then(|p| Some(p.width? as f64 / p.height? as f64))).flatten(),
            location_type: "FileSystem",
            media_type,
            user_data: shape.user_data().then(|| UserDataResource::new(user_data, item, series.or(album))),
            genre_items: shape.has("Genres").then(|| item.genres.try_loaded().into_iter().flatten().map(|g| NameId { name: g.name.clone(), id: g.id.simple().to_string() }).collect()),
            width: video.and_then(|v| v.width).filter(|_| shape.has("Width")),
            height: video.and_then(|v| v.height).filter(|_| shape.has("Height")),
            is_hd: video.filter(|_| shape.has("IsHD")).map(|v| v.width.unwrap_or(0) >= 1260),
            can_delete: None,
            media_sources: None,
            media_streams: None,
            chapters: None,
            part_count: item.part_count.filter(|&n| n > 1).map(|n| n as usize),
            can_download: shape.has("CanDownload").then_some(playable),
            play_access: shape.has("PlayAccess").then_some("Full"),
            display_preferences_id: shape.has("DisplayPreferencesId").then(|| item.id.simple().to_string()),
            enable_media_source_display: shape.has("EnableMediaSourceDisplay").then_some(true),
            lock_data: shape.has("Settings").then_some(false),
            status: item.status.clone().filter(|_| item.kind == "Series"),
            local_trailer_count: shape.has("LocalTrailerCount").then_some(0),
            special_feature_count: shape.has("SpecialFeatureCount").then_some(0),
            locked_fields: shape.has("Settings").then_some([]),
            external_urls: shape.has("ExternalUrls").then(|| external_urls(item)),
            remote_trailers: shape.has("RemoteTrailers").then_some([]),
            production_locations: (shape.has("ProductionLocations") && item.kind == "Movie").then_some([]),
            parent_thumb_item_id,
            parent_thumb_image_tag: parent_thumb,
            artists: artist_names(item).to_vec(),
            artist_items: artist_refs(artist_names(item), artists),
            album_artists: album_source.map_or(Vec::new(), |a| artist_refs(artist_names(a), artists)),
            album_artist: album_source.and_then(|a| artist_names(a).first()).cloned(),
            album: album.map(|a| a.name.clone()),
            album_id: album.map(|a| a.id),
            album_primary_image_tag: album_tags.and_then(|t| t.primary.clone()),
        }
    }
}

fn people(item: &Item, primary: bool) -> Vec<PersonRef> {
    let mut people: Vec<_> = item.people.try_loaded().into_iter().flatten().collect();
    let rank = |kind: &str| ["Actor", "GuestStar", "Director", "Writer", "Producer"].iter().position(|k| *k == kind).unwrap_or(5);
    people.sort_by_key(|p| (rank(&p.join.kind), p.join.position));
    people.into_iter().map(|p| person(p, primary)).collect()
}

fn person(p: &laravel::model::Joined<Person, ItemPerson>, primary: bool) -> PersonRef {
    PersonRef { name: p.name.clone(), id: p.id.simple().to_string(), role: p.join.role.clone(), kind: p.join.kind.clone(), primary_image_tag: primary.then(|| image_in(&p.images, "Primary").map(image_tag)).flatten() }
}

/// Studios have no table: their id is Jellyfin's, derived from the name, so filters can map it back.
pub fn studio_id(name: &str) -> String {
    // Hashing the name costs more than the rest of a studio's entry; a library has a few hundred studios at most.
    static IDS: std::sync::LazyLock<std::sync::RwLock<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);
    if let Some(id) = IDS.read().unwrap_or_else(std::sync::PoisonError::into_inner).get(name) {
        return id.clone();
    }
    let id = crate::jellyfin::name_id::name_id("Studio", name).simple().to_string();
    IDS.write().unwrap_or_else(std::sync::PoisonError::into_inner).insert(name.to_owned(), id.clone());
    id
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserDataResource {
    pub playback_position_ticks: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_percentage: Option<f64>,
    pub play_count: i32,
    pub is_favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub likes: Option<bool>,
    pub played: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_played_date: Option<String>,
    pub key: String,
    #[serde(serialize_with = "id")]
    pub item_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplayed_item_count: Option<u64>,
}

impl UserDataResource {
    pub fn new(data: Option<&UserItem>, item: &Item, series: Option<&Item>) -> Self {
        let Some(data) = data else {
            return Self { playback_position_ticks: 0, played_percentage: None, play_count: 0, is_favorite: false, likes: None, played: false,
                last_played_date: None, key: data_key(item, series), item_id: item.id, unplayed_item_count: None };
        };
        let runtime = item.runtime_seconds.filter(|r| *r > 0);
        Self {
            playback_position_ticks: ticks(data.position_seconds),
            played_percentage: runtime.filter(|_| data.position_seconds > 0).map(|r| 100.0 * f64::from(data.position_seconds) / f64::from(r)),
            play_count: data.play_count,
            is_favorite: data.is_favorite,
            likes: data.likes,
            played: data.played,
            last_played_date: data.last_played_at.map(|t| t.to_string()),
            key: data.data_key.clone().unwrap_or_else(|| data_key(item, series)),
            item_id: item.id,
            unplayed_item_count: None,
        }
    }
}

/// The item a data key is built from: the series of a season or episode, the album of a track.
pub async fn key_parent(item: &Item) -> laravel::Result<Option<Item>> {
    let id = match item.kind.as_str() {
        "Episode" | "Season" => item.series_id,
        "Audio" => item.parent_id,
        _ => None,
    };
    match id {
        Some(id) => Item::find(id).await,
        None => Ok(None),
    }
}

/// Jellyfin 12.4's first user data key (`GetUserDataKeys()[0]`): a movie's TMDb or IMDb id, a series' custom, TVDB
/// or IMDb id, a season or an episode its series' key with `SSS` or `SSSEEE`, a track `Artist-Album-DDDD-TTTTName`,
/// an album its MusicBrainz release group or album id or `Artist-Name`, a music artist `Artist-Musicbrainz-id` or
/// `Artist-Name`, otherwise the hyphenated id. `parent` is the series of a season or episode, the album of a track.
/// shortcut: people and extras (not items here) keep the id, and a row saved under an older key is not looked up; upgrade if a client reads them.
pub fn data_key(item: &Item, parent: Option<&Item>) -> String {
    let provider = |item: &Item, names: &[&str]| names.iter().find_map(|n| item.provider_ids.as_ref().and_then(|p| p.get(*n)).filter(|v| !v.is_empty()).cloned());
    let own = || item.id.hyphenated().to_string();
    let series_key = |s: &Item| provider(s, &["Custom", "Tvdb", "Imdb"]).unwrap_or_else(|| s.id.hyphenated().to_string());
    let first_artist = |a: &Item| a.artists.as_ref().and_then(|a| a.first()).filter(|a| !a.is_empty()).cloned();
    match (item.kind.as_str(), parent) {
        ("MusicArtist", _) => match provider(item, &["MusicBrainzArtist"]) {
            Some(id) => format!("Artist-Musicbrainz-{id}"),
            None => format!("Artist-{}", Item::remove_diacritics(&item.name)),
        },
        ("MusicAlbum", _) => match (provider(item, &["MusicBrainzReleaseGroup"]), provider(item, &["MusicBrainzAlbum"]), first_artist(item)) {
            (Some(id), ..) => format!("MusicAlbum-MusicBrainzReleaseGroup-{id}"),
            (None, Some(id), _) => format!("MusicAlbum-Musicbrainz-{id}"),
            (None, None, Some(artist)) => format!("{artist}-{}", item.name),
            _ => own(),
        },
        ("Audio", _) => {
            let track = item.index_number.map_or(String::new(), |n| format!("{n:04}"));
            let track = item.parent_index_number.map_or(track.clone(), |d| format!("{d:04}-{track}"));
            let mut key = format!("{track}{}", item.name);
            if let Some(album) = parent.filter(|a| !a.name.is_empty()) {
                key = format!("{}-{key}", album.name);
            }
            // The album artist prefixes the key even when the album has no name.
            match parent.and_then(first_artist) {
                Some(artist) => format!("{artist}-{key}"),
                None => key,
            }
        }
        ("Movie" | "Video" | "MusicVideo" | "Trailer", _) => provider(item, &["Tmdb", "Imdb"]).unwrap_or_else(own),
        ("Series", _) => series_key(item),
        ("Season", Some(s)) => format!("{}{:03}", series_key(s), item.index_number.unwrap_or(0)),
        ("Episode", Some(s)) => match (item.parent_index_number, item.index_number) {
            (Some(season), Some(episode)) => format!("{}{season:03}{episode:03}", series_key(s)),
            _ => own(),
        },
        _ => own(),
    }
}

/// The name of a version as Jellyfin shows it: its file name without the extension and, when it starts with the
/// folder name, without that prefix. Without a path, the item name.
fn source_name(item: &Item) -> String {
    let Some(path) = item.path.as_deref() else { return item.name.clone() };
    let (dir, last) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let folder = dir.rsplit('/').next().unwrap_or_default();
    let rest = match stem.get(..folder.len()) {
        Some(head) if !folder.is_empty() && stem.len() > folder.len() && head.eq_ignore_ascii_case(folder) => stem[folder.len()..].trim_start_matches([' ', '-']),
        _ => stem,
    };
    if rest.is_empty() { stem.to_owned() } else { rest.to_owned() }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSourceResource {
    pub protocol: &'static str,
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: &'static str,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub name: String,
    pub is_remote: bool,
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
    pub media_streams: Vec<MediaStreamResource>,
    pub media_attachments: Vec<MediaAttachmentResource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_http_headers: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_container: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaAttachmentResource {
    pub index: Option<i64>,
    pub codec: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub delivery_url: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ChapterResource {
    pub name: Option<String>,
    pub start_position_ticks: i64,
    pub image_date_modified: &'static str,
}

/// Jellyfin's DateTime.MinValue, sent where a date is unknown or never set.
pub const NEVER: &str = "0001-01-01T00:00:00.0000000Z";

/// Streams are stored in snake_case at import; `playback::info` switches to HLS when needed.
/// The probed container bitrate; for items probed before it was kept, size over runtime, else the tracks' sum.
fn container_bitrate(item: &Item, media: &Media) -> Option<i64> {
    let average = item.size.zip(item.runtime_seconds).filter(|(_, r)| *r > 0).map(|(size, runtime)| size * 8 / i64::from(runtime));
    let sum = media.streams.iter().filter(|s| !s.is_external).filter_map(|s| s.bit_rate).sum::<i64>();
    media.bitrate.or(average).or((sum > 0).then_some(sum)).filter(|&b| b > 0)
}

pub fn media_source(item: &Item, culture: &str) -> MediaSourceResource {
    let media = item.media.clone().unwrap_or_default();
    let streams = &media.streams;
    MediaSourceResource {
        protocol: "File",
        id: item.id.simple().to_string(),
        kind: "Default",
        container: media.format.clone().or_else(|| media.container.clone()),
        size: item.size,
        name: source_name(item),
        is_remote: false,
        run_time_ticks: run_time_ticks(item),
        supports_direct_play: true,
        supports_direct_stream: true,
        supports_transcoding: true,
        video_type: "VideoFile",
        transcoding_sub_protocol: "http".into(),
        bitrate: container_bitrate(item, &media),
        e_tag: item.id.simple().to_string(),
        gen_pts_input: false,
        has_segments: false,
        ignore_dts: false,
        ignore_index: false,
        is_infinite_stream: false,
        read_at_native_framerate: false,
        requires_closing: false,
        requires_looping: false,
        requires_opening: false,
        supports_probing: true,
        use_most_compatible_transcoding_profile: false,
        default_audio_stream_index: default_stream(&media, "Audio"),
        default_subtitle_stream_index: Some(default_stream(&media, "Subtitle")),
        media_streams: media_streams(&media, culture),
        media_attachments: streams.iter().filter(|s| s.file_name.is_some()).map(|s| attachment(s, item.id)).collect(),
        required_http_headers: Some(HashMap::new()),
        formats: Some(Vec::new()),
        transcoding_url: None,
        transcoding_container: None,
    }
}

/// `media_source` as the item DTO gives it (`NormalizeMediaSourceContainers`): a probed list such as `mkv,webm`
/// becomes the file extension when it is in the list, else the first entry. PlaybackInfo keeps the list.
pub fn dto_media_source(item: &Item, culture: &str) -> MediaSourceResource {
    let mut source = media_source(item, culture);
    source.container = source.container.map(|c| dto_container(&c, item.path.as_deref()));
    source
}

pub fn dto_container(container: &str, path: Option<&str>) -> String {
    let list: Vec<&str> = container.split(',').collect();
    if list.len() < 2 {
        return container.to_owned();
    }
    let ext = path.and_then(|p| p.rsplit('/').next()).and_then(|f| f.rsplit_once('.')).map(|(_, e)| e);
    ext.and_then(|e| list.iter().find(|c| c.eq_ignore_ascii_case(e))).map_or(list[0], |_| ext.unwrap_or_default()).to_owned()
}

/// The tracks of a file other than its attachments, labelled in `culture`.
pub fn media_streams(media: &Media, culture: &str) -> Vec<MediaStreamResource> {
    media.streams.iter().filter(|s| s.file_name.is_none()).map(|s| MediaStreamResource::new(s, culture)).collect()
}

pub fn chapters(media: &Media) -> Vec<ChapterResource> {
    media.chapters.iter().map(|c| ChapterResource { name: c.name.clone(), start_position_ticks: (c.start_seconds * TICKS as f64) as i64, image_date_modified: NEVER }).collect()
}

fn attachment(s: &MediaStream, id: Uuid) -> MediaAttachmentResource {
    MediaAttachmentResource {
        index: s.index,
        codec: s.codec.clone(),
        file_name: s.file_name.clone(),
        mime_type: s.mime_type.clone(),
        delivery_url: format!("/Videos/{0}/{0}/Attachments/{1}", id.simple(), s.index.unwrap_or_default()),
    }
}

/// The default track of a kind, else its first, else -1 (none).
fn default_stream(media: &Media, kind: &str) -> i64 {
    let streams: Vec<&MediaStream> = media.streams.iter().filter(|s| s.kind == kind).collect();
    let stream = streams.iter().copied().find(|s| s.is_default).or(streams.first().copied());
    stream.and_then(|s| s.index).unwrap_or(-1)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserResource {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub name: String,
    pub server_id: String,
    pub has_password: bool,
    pub has_configured_password: bool,
    pub last_login_date: Option<String>,
    pub last_activity_date: Option<String>,
    pub configuration: UserConfiguration,
    pub policy: UserPolicy,
    pub enable_auto_login: bool,
    pub has_configured_easy_password: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_tag: Option<String>,
}

/// The user's policy, with the admin and disabled flags taken from their columns.
pub fn policy(user: &User) -> UserPolicy {
    UserPolicy { is_administrator: user.is_admin, is_disabled: user.is_disabled, ..user.policy.clone().unwrap_or_default() }
}

impl UserResource {
    pub fn new(user: &User, server_id: &str) -> Self {
        Self {
            id: user.id,
            name: user.name.clone(),
            server_id: server_id.to_owned(),
            has_password: true,
            has_configured_password: true,
            last_login_date: user.last_login_at.map(|t| t.to_string()),
            last_activity_date: user.last_activity_at.map(|t| t.to_string()),
            configuration: user.configuration.clone().unwrap_or_default(),
            policy: policy(user),
            enable_auto_login: false,
            has_configured_easy_password: false,
            primary_image_tag: user.image.as_ref().map(image_tag),
        }
    }
}

/// Names the culture of every answer in `Content-Language`, like Jellyfin 12's request localization.
#[laravel::http::middleware]
pub async fn content_language(request: laravel::prelude::Request, next: laravel::http::Next) -> laravel::prelude::Response {
    let culture = culture(&request).await.unwrap_or_else(|_| "en-US".to_owned());
    next.run(request).await.with_header("content-language", culture)
}

#[cfg(test)]
mod tests {
    #[test]
    fn exact_ticks_replace_whole_seconds_only_when_they_agree() {
        assert_eq!(super::exact_ticks(Some(300_210_000), 30), 300_210_000);
        assert_eq!(super::exact_ticks(Some(300_210_000), 90), 900_000_000);
        assert_eq!(super::exact_ticks(None, 30), 300_000_000);
    }

    #[test]
    fn dto_container_picks_the_extension_from_a_probed_list() {
        assert_eq!(super::dto_container("mkv,webm", Some("/a/b.MKV")), "MKV");
        assert_eq!(super::dto_container("mov,mp4,m4a", Some("/a/b.avi")), "mov");
        assert_eq!(super::dto_container("mp4", Some("/a/b.mkv")), "mp4");
    }

    #[test]
    fn image_tags_keep_their_value() {
        let image = crate::models::Image { disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        let old = format!("{}{}{}", serde_json::json!(image.disk), serde_json::json!(image.path), serde_json::json!(image.modified));
        assert_eq!(super::image_tag(&image), hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(old)[..16]));
    }
}
