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
fn opt_f32<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => serializer.serialize_f32(*v as f32),
        None => serializer.serialize_none(),
    }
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
    pub original_language: Option<String>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub normalization_gain: Option<f64>,
    #[serde(serialize_with = "opt_f32")]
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
    pub extra_type: Option<String>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub series_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_name: Option<String>,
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
        let glance = item.media.as_ref().map(|m| m.glance()).unwrap_or_default();
        let streams = &glance.streams;
        let shown = |kind: &str| shape.image_limit(kind) > 0;
        let backdrops = shape.image_limit("Backdrop");
        let parent_backdrops: &[String] = series_tags.map_or(&[], |t| t.backdrops.as_slice());
        let parent_logo = series_tags.and_then(|t| t.logo.clone());
        let parent_thumb = series_tags.and_then(|t| t.thumb.clone());
        let video = streams.iter().find(|s| s.kind == "Video");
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
            run_time_ticks: item.runtime_seconds.map(ticks),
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
            extra_type: item.extra_type.clone(),
            parent_id: item.parent_id.or(item.library_id).filter(|_| shape.has("ParentId")),
            series_id: item.series_id,
            series_name: series.map(|s| s.name.clone()),
            series_primary_image_tag: series_tags.and_then(|t| t.primary.clone()),
            season_id: season.map(|s| s.id),
            season_name: season.map(|s| s.name.clone()),
            parent_backdrop_item_id,
            parent_backdrop_image_tags: (!parent_backdrops.is_empty()).then(|| parent_backdrops.to_vec()),
            parent_logo_item_id,
            parent_logo_image_tag: parent_logo,
            container: glance.container.clone(),
            has_subtitles: streams.iter().any(|s| s.kind == "Subtitle"),
            video_type: (media_type == "Video").then_some("VideoFile"),
            child_count,
            air_days: (item.kind == "Series").then(Vec::new),
            recursive_item_count: None,
            people: shape.has("People").then(|| people(item, shown("Primary"))),
            image_tags: shape.images().then_some(image_tags),
            backdrop_image_tags: (backdrops > 0).then_some(backdrop_image_tags),
            image_blur_hashes: blur_hashes,
            trickplay: shape.has("Trickplay").then(|| crate::jellyfin::api::trickplay::info(item.id, glance.trickplay.as_ref()).or_else(|| (playable && item.kind != "Audio").then(HashMap::new))).flatten(),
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
    crate::jellyfin::name_id::name_id("Studio", name).simple().to_string()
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
    pub part_count: usize,
    pub additional_parts: Vec<String>,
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
    pub bitrate: i64,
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
    pub chapters: Vec<ChapterResource>,
    /// Set by playback only, which adds these keys to the sources it returns.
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
pub struct MediaStreamResource {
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
    #[serde(rename = "IsAVC")]
    pub is_avc: bool,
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
pub fn media_source(item: &Item, culture: &str) -> MediaSourceResource {
    let media = item.media.clone().unwrap_or_default();
    let streams = &media.streams;
    MediaSourceResource {
        part_count: media.additional_parts.len() + 1,
        additional_parts: media.additional_parts.clone(),
        protocol: "File",
        id: item.id.simple().to_string(),
        kind: "Default",
        container: media.container.clone(),
        size: item.size,
        name: source_name(item),
        is_remote: false,
        run_time_ticks: item.runtime_seconds.map(ticks),
        supports_direct_play: true,
        supports_direct_stream: true,
        supports_transcoding: true,
        video_type: "VideoFile",
        transcoding_sub_protocol: "http".into(),
        bitrate: streams.iter().filter_map(|s| s.bit_rate).sum(),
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
        media_streams: streams.iter().filter(|s| s.file_name.is_none()).map(|s| MediaStreamResource::new(s, culture)).collect(),
        media_attachments: streams.iter().filter(|s| s.file_name.is_some()).map(|s| attachment(s, item.id)).collect(),
        chapters: media.chapters.iter().map(|c| ChapterResource { name: c.name.clone(), start_position_ticks: (c.start_seconds * TICKS as f64) as i64, image_date_modified: NEVER }).collect(),
        required_http_headers: None,
        formats: None,
        transcoding_url: None,
        transcoding_container: None,
    }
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

/// ISO 639-2 (bibliographic and terminology), then 639-1 codes; French and English names.
pub(crate) const LANGUAGES: &[(&str, &str, &str)] = &[
    ("eng en", "Anglais", "English"), ("fre fra fr", "Français", "French"), ("ger deu de", "Allemand", "German"),
    ("spa es", "Espagnol", "Spanish"), ("ita it", "Italien", "Italian"), ("por pt", "Portugais", "Portuguese"),
    ("jpn ja", "Japonais", "Japanese"), ("chi zho zh", "Chinois", "Chinese"), ("kor ko", "Coréen", "Korean"),
    ("rus ru", "Russe", "Russian"), ("ara ar", "Arabe", "Arabic"), ("hin hi", "Hindi", "Hindi"),
    ("dut nld nl", "Néerlandais", "Dutch"), ("pol pl", "Polonais", "Polish"), ("tur tr", "Turc", "Turkish"),
    ("swe sv", "Suédois", "Swedish"), ("nor nob no nn", "Norvégien", "Norwegian"), ("dan da", "Danois", "Danish"),
    ("fin fi", "Finnois", "Finnish"), ("gre ell el", "Grec", "Greek"), ("heb he", "Hébreu", "Hebrew"),
    ("hun hu", "Hongrois", "Hungarian"), ("cze ces cs", "Tchèque", "Czech"), ("rum ron ro", "Roumain", "Romanian"),
    ("tha th", "Thaï", "Thai"), ("vie vi", "Vietnamien", "Vietnamese"), ("ind id", "Indonésien", "Indonesian"),
    ("ukr uk", "Ukrainien", "Ukrainian"), ("cat ca", "Catalan", "Catalan"), ("per fas fa", "Persan", "Persian"),
    ("hrv hr", "Croate", "Croatian"), ("srp sr", "Serbe", "Serbian"), ("bul bg", "Bulgare", "Bulgarian"),
    ("slo slk sk", "Slovaque", "Slovak"), ("slv sl", "Slovène", "Slovenian"), ("lav lv", "Letton", "Latvian"),
    ("lit lt", "Lituanien", "Lithuanian"), ("est et", "Estonien", "Estonian"), ("ice isl is", "Islandais", "Icelandic"),
];

/// The name of a track's language in the UI culture's language when French, else English; unknown codes stay.
pub(crate) fn language_name(code: &str, culture: &str) -> String {
    let french = culture.split('-').next() == Some("fr");
    match LANGUAGES.iter().find(|(codes, _, _)| codes.split(' ').any(|c| c == code)) {
        Some((_, fr, en)) => (if french { fr } else { en }).to_string(),
        None => code.to_owned(),
    }
}

/// Default, External, HearingImpaired, Forced, Undefined, as Jellyfin localizes them for audio and subtitle tracks.
fn stream_labels(culture: &str) -> [&'static str; 5] {
    if culture.split('-').next() == Some("fr") {
        ["Par défaut", "Externe", "Malentendants", "Forcé", "Non défini"]
    } else {
        ["Default", "External", "Hearing Impaired", "Forced", "Undefined"]
    }
}

impl MediaStreamResource {
    /// Adds the labels clients show in track menus, derived from the stored probe.
    pub fn new(s: &MediaStream, culture: &str) -> Self {
        let hdr = matches!(s.color_transfer.as_deref(), Some("smpte2084" | "arib-std-b67"));
        let upper = s.codec.as_deref().unwrap_or_default().to_uppercase();
        let title = match s.kind.as_str() {
            "Video" => {
                let res = match s.width.unwrap_or(0) { w if w >= 3800 => "4K", w if w >= 2500 => "1440p", w if w >= 1900 => "1080p", w if w >= 1200 => "720p", _ => "SD" };
                format!("{res} {upper} {}", if hdr { "HDR" } else { "SDR" })
            }
            _ => {
                let base = s.title.clone().unwrap_or_else(|| format!("{upper} {}", s.channel_layout.as_deref().unwrap_or_default()).trim().to_owned());
                let flags = [s.is_default, s.is_forced, s.is_original].into_iter().zip(["Default", "Forced", "Original"]).filter(|(on, _)| *on).map(|(_, f)| f);
                [base].into_iter().chain(s.language.as_deref().map(|code| language_name(code, culture))).chain(flags.map(String::from)).collect::<Vec<_>>().join(" - ")
            }
        };
        let video = s.kind == "Video";
        let subtitle = s.kind == "Subtitle";
        let labels = matches!(s.kind.as_str(), "Audio" | "Subtitle").then(|| stream_labels(culture));
        let text = TEXT_SUBTITLE_CODECS.contains(&s.codec.as_deref().unwrap_or_default());
        Self {
            index: s.index,
            kind: s.kind.clone(),
            codec: s.codec.clone(),
            language: s.language.clone(),
            title: s.title.clone(),
            file_name: s.file_name.clone(),
            mime_type: s.mime_type.clone(),
            is_default: s.is_default,
            is_forced: s.is_forced,
            is_external: s.is_external,
            is_hearing_impaired: s.is_hearing_impaired.unwrap_or(false),
            uploaded: s.uploaded,
            channels: s.channels,
            channel_layout: s.channel_layout.clone(),
            bit_rate: s.bit_rate,
            bit_depth: s.bit_depth,
            sample_rate: s.sample_rate,
            width: s.width,
            height: s.height,
            average_frame_rate: s.average_frame_rate,
            real_frame_rate: s.real_frame_rate,
            profile: s.profile.clone(),
            level: s.level,
            pixel_format: s.pixel_format.clone(),
            color_primaries: s.color_primaries.clone(),
            color_space: s.color_space.clone(),
            color_transfer: s.color_transfer.clone(),
            aspect_ratio: s.aspect_ratio.clone(),
            ref_frames: s.ref_frames,
            time_base: s.time_base.clone(),
            is_interlaced: s.is_interlaced.unwrap_or(false),
            path: s.path.clone(),
            is_avc: s.codec.as_deref() == Some("h264"),
            display_title: title,
            is_text_subtitle_stream: text,
            supports_external_stream: text,
            video_range: if !video { "Unknown" } else if hdr { "HDR" } else { "SDR" },
            video_range_type: match s.color_transfer.as_deref() { _ if !video => "Unknown", Some("smpte2084") => "HDR10", Some("arib-std-b67") => "HLG", _ => "SDR" },
            audio_spatial_format: match (s.kind == "Audio", s.profile.as_deref().map(str::to_lowercase)) {
                (true, Some(p)) if p.contains("dolby atmos") => "DolbyAtmos",
                (true, Some(p)) if p.contains("dts:x") => "DTSX",
                _ => "None",
            },
            is_anamorphic: video.then_some(false),
            reference_frame_rate: s.average_frame_rate.filter(|r| *r < 1000.0).or(s.real_frame_rate).filter(|_| video),
            localized_default: labels.map(|l| l[0]),
            localized_external: labels.map(|l| l[1]),
            localized_hearing_impaired: subtitle.then(|| labels.map(|l| l[2])).flatten(),
            localized_forced: subtitle.then(|| labels.map(|l| l[3])).flatten(),
            localized_undefined: subtitle.then(|| labels.map(|l| l[4])).flatten(),
            is_original: s.is_original,
            localized_language: s.language.as_deref().filter(|_| matches!(s.kind.as_str(), "Audio" | "Subtitle")).filter(|c| !c.is_empty()).map(|code| language_name(code, culture)),
            localized_original: (s.kind == "Audio").then(|| "Original".to_owned()),
            delivery_method: None,
            delivery_url: None,
            is_external_url: None,
        }
    }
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
    fn image_tags_keep_their_value() {
        let image = crate::models::Image { disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        let old = format!("{}{}{}", serde_json::json!(image.disk), serde_json::json!(image.path), serde_json::json!(image.modified));
        assert_eq!(super::image_tag(&image), hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(old)[..16]));
    }
}
