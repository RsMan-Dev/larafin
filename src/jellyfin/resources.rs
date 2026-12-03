//! Jellyfin's shapes for our models: the keys are written in PascalCase here.

use std::collections::{BTreeMap, HashMap};

use laravel::db;
use laravel::str::Uuid;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::api::trickplay::TrickplayInfo;
use crate::jellyfin::pascal::Verbatim;
use crate::models::{Image, Item, ItemPerson, Media, MediaStream, Person, User, UserItem};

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

pub fn ticks(seconds: impl Into<i64>) -> i64 {
    seconds.into() * TICKS
}

/// The server's UI culture (`UICulture` in its system settings), which names the languages of the tracks.
pub async fn culture() -> laravel::Result<String> {
    let system = dashboard::section("system", laravel::config().section::<Server>()).await?;
    Ok(system["UICulture"].as_str().unwrap_or("en-US").to_owned())
}

/// Changes when the file changes, so clients can cache images by it. The key is the JSON text of its fields, as it was hashed before.
pub fn image_tag(image: &Image) -> String {
    let key = format!("{}{}{}", json!(image.disk), json!(image.path), json!(image.modified));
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

/// A dashboard section or a user's image kept as JSON, read as an image; an empty section holds none.
pub fn as_image(value: &Value) -> Option<Image> {
    serde_json::from_value(value.clone()).ok()
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemResource<'a> {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub server_id: &'a str,
    pub name: &'a str,
    pub sort_name: &'a str,
    pub original_title: Option<&'a str>,
    #[serde(rename = "Type")]
    pub kind: &'a str,
    pub is_folder: bool,
    pub overview: Option<&'a str>,
    pub taglines: Vec<&'a str>,
    pub production_year: Option<i32>,
    pub premiere_date: Option<String>,
    pub end_date: Option<String>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub run_time_ticks: Option<i64>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub official_rating: Option<&'a str>,
    pub genres: Vec<&'a str>,
    pub tags: Option<&'a Vec<String>>,
    pub studios: Vec<Value>,
    pub provider_ids: Verbatim<Option<&'a BTreeMap<String, String>>>,
    pub date_created: String,
    #[serde(serialize_with = "opt_id")]
    pub parent_id: Option<Uuid>,
    #[serde(serialize_with = "opt_id")]
    pub series_id: Option<Uuid>,
    pub series_name: Option<&'a str>,
    pub series_primary_image_tag: Option<String>,
    #[serde(serialize_with = "opt_id")]
    pub season_id: Option<Uuid>,
    pub season_name: Option<&'a str>,
    #[serde(serialize_with = "opt_id")]
    pub parent_backdrop_item_id: Option<Uuid>,
    pub parent_backdrop_image_tags: Vec<String>,
    #[serde(serialize_with = "opt_id")]
    pub parent_logo_item_id: Option<Uuid>,
    pub parent_logo_image_tag: Option<String>,
    pub container: Option<&'a str>,
    pub has_subtitles: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recursive_item_count: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Value>,
    pub image_tags: Map<String, Value>,
    pub backdrop_image_tags: Vec<String>,
    pub image_blur_hashes: Verbatim<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay: Option<Verbatim<HashMap<String, HashMap<String, TrickplayInfo>>>>,
    pub primary_image_aspect_ratio: Option<f64>,
    pub location_type: &'static str,
    pub media_type: &'static str,
    pub user_data: UserDataResource,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub genre_items: Vec<Value>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    #[serde(rename = "IsHD")]
    pub is_hd: Option<bool>,
    pub can_delete: bool,
    pub can_download: bool,
    pub play_access: &'static str,
    pub display_preferences_id: String,
    pub enable_media_source_display: bool,
    pub lock_data: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<&'a str>,
    pub local_trailer_count: u8,
    #[serde(serialize_with = "opt_id")]
    pub parent_thumb_item_id: Option<Uuid>,
    pub parent_thumb_image_tag: Option<String>,
}

impl<'a> ItemResource<'a> {
    /// `related` holds the series and seasons of the items being listed.
    pub fn new(item: &'a Item, user_data: Option<&UserItem>, related: &'a HashMap<Uuid, Item>, child_count: Option<u64>, server_id: &'a str) -> Self {
        let series = item.series_id.and_then(|id| related.get(&id));
        let season = item.parent_id.filter(|_| item.kind == "Episode").and_then(|id| related.get(&id));
        let streams = item.media.as_ref().map_or(&[][..], |m| m.streams.as_slice());
        let parent_backdrops: Vec<String> = series.map(|s| images(s).iter().filter(|i| i.kind == "Backdrop").map(image_tag).collect()).unwrap_or_default();
        let parent_logo = series.and_then(|s| image(s, "Logo", 0)).map(image_tag);
        let parent_thumb = series.and_then(|s| image(s, "Thumb", 0)).map(image_tag);
        let video = streams.iter().find(|s| s.kind == "Video");
        let (mut image_tags, mut blur_hashes, mut backdrop_image_tags) = (Map::new(), Map::new(), Vec::new());
        for image in images(item) {
            let (kind, tag) = (image.kind.as_str(), image_tag(image));
            if let Some(hash) = &image.blurhash {
                blur_hashes.entry(kind).or_insert_with(|| json!({}))[&tag] = hash.as_str().into();
            }
            if kind == "Backdrop" {
                backdrop_image_tags.push(tag);
            } else {
                image_tags.entry(kind).or_insert(tag.into());
            }
        }
        let playable = matches!(item.kind.as_str(), "Movie" | "Episode");
        Self {
            id: item.id,
            server_id,
            name: &item.name,
            sort_name: &item.sort_name,
            original_title: item.original_title.as_deref(),
            kind: &item.kind,
            is_folder: !playable,
            overview: item.overview.as_deref(),
            taglines: item.tagline.as_deref().into_iter().collect(),
            production_year: item.year,
            premiere_date: item.premiere_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            end_date: item.end_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            index_number: item.index_number,
            parent_index_number: item.parent_index_number,
            run_time_ticks: item.runtime_seconds.map(ticks),
            community_rating: item.community_rating,
            critic_rating: item.critic_rating,
            official_rating: item.official_rating.as_deref(),
            genres: item.genres.try_loaded().into_iter().flatten().map(|g| g.name.as_str()).collect(),
            tags: item.tags.as_deref(),
            studios: item.studios.iter().flat_map(|s| s.iter()).map(|name| json!({ "Name": name, "Id": studio_id(name) })).collect(),
            provider_ids: Verbatim(item.provider_ids.as_deref()),
            date_created: item.created_at.to_string(),
            parent_id: item.parent_id.or(item.library_id),
            series_id: item.series_id,
            series_name: series.map(|s| s.name.as_str()),
            series_primary_image_tag: series.and_then(|s| image(s, "Primary", 0)).map(image_tag),
            season_id: season.map(|s| s.id),
            season_name: season.map(|s| s.name.as_str()),
            parent_backdrop_item_id: series.filter(|_| !parent_backdrops.is_empty()).map(|s| s.id),
            parent_backdrop_image_tags: parent_backdrops,
            parent_logo_item_id: series.filter(|_| parent_logo.is_some()).map(|s| s.id),
            parent_logo_image_tag: parent_logo,
            container: item.media.as_ref().and_then(|m| m.container.as_deref()),
            has_subtitles: streams.iter().any(|s| s.kind == "Subtitle"),
            video_type: playable.then_some("VideoFile"),
            child_count,
            recursive_item_count: None,
            people: people(item),
            image_tags,
            backdrop_image_tags,
            image_blur_hashes: Verbatim(blur_hashes),
            trickplay: crate::jellyfin::api::trickplay::info(item).map(Verbatim),
            primary_image_aspect_ratio: image(item, "Primary", 0).and_then(|p| Some(p.width? as f64 / p.height? as f64)),
            location_type: "FileSystem",
            media_type: if playable { "Video" } else { "Unknown" },
            user_data: UserDataResource::new(user_data, item),
            genre_items: item.genres.try_loaded().into_iter().flatten().map(|g| json!({ "Name": g.name, "Id": g.id.simple().to_string() })).collect(),
            width: video.and_then(|v| v.width),
            height: video.and_then(|v| v.height),
            is_hd: video.map(|v| v.width.unwrap_or(0) >= 1260),
            can_delete: false,
            can_download: playable,
            play_access: "Full",
            display_preferences_id: item.id.simple().to_string(),
            enable_media_source_display: true,
            lock_data: false,
            status: (item.kind == "Series").then(|| item.status.as_deref().unwrap_or(if item.end_date.is_some() { "Ended" } else { "Continuing" })),
            local_trailer_count: 0,
            parent_thumb_item_id: series.filter(|_| parent_thumb.is_some()).map(|s| s.id),
            parent_thumb_image_tag: parent_thumb,
        }
    }
}

fn people(item: &Item) -> Vec<Value> {
    let mut people: Vec<_> = item.people.try_loaded().into_iter().flatten().collect();
    let rank = |kind: &str| ["Actor", "GuestStar", "Director", "Writer", "Producer"].iter().position(|k| *k == kind).unwrap_or(5);
    people.sort_by_key(|p| (rank(&p.join.kind), p.join.position));
    people.into_iter().map(person).collect()
}

fn person(p: &laravel::model::Joined<Person, ItemPerson>) -> Value {
    json!({ "Name": p.name, "Id": p.id.simple().to_string(), "Role": p.join.role, "Type": p.join.kind,
        "PrimaryImageTag": image_in(&p.images, "Primary").map(image_tag) })
}

/// Studios have no table: their id is derived from the name, so filters can map it back.
pub fn studio_id(name: &str) -> String {
    crate::jellyfin::auth::hash(&format!("studio:{}", name.to_lowercase()))[..32].to_owned()
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserDataResource {
    pub playback_position_ticks: i64,
    pub played_percentage: Option<f64>,
    pub play_count: i32,
    pub is_favorite: bool,
    pub likes: Option<bool>,
    pub played: bool,
    pub last_played_date: Option<String>,
    pub key: String,
    #[serde(serialize_with = "id")]
    pub item_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplayed_item_count: Option<u64>,
}

impl UserDataResource {
    pub fn new(data: Option<&UserItem>, item: &Item) -> Self {
        let Some(data) = data else {
            return Self { playback_position_ticks: 0, played_percentage: None, play_count: 0, is_favorite: false, likes: None, played: false,
                last_played_date: None, key: item.id.simple().to_string(), item_id: item.id, unplayed_item_count: None };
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
            key: item.id.simple().to_string(),
            item_id: item.id,
            unplayed_item_count: None,
        }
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

#[derive(Serialize)]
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
    pub transcoding_sub_protocol: &'static str,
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
    pub default_subtitle_stream_index: i64,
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
    pub transcoding_container: Option<&'static str>,
}

#[derive(Serialize)]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_hearing_impaired: Option<bool>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub real_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_interlaced: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "IsAVC")]
    pub is_avc: bool,
    pub display_title: String,
    pub is_text_subtitle_stream: bool,
    pub supports_external_stream: bool,
    pub video_range: &'static str,
    pub video_range_type: &'static str,
    /// Set by playback: how a client gets the track (External, Encode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaAttachmentResource {
    pub index: Option<i64>,
    pub codec: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub delivery_url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ChapterResource {
    pub name: Option<String>,
    pub start_position_ticks: i64,
}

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
        transcoding_sub_protocol: "http",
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
        default_subtitle_stream_index: default_stream(&media, "Subtitle"),
        media_streams: streams.iter().filter(|s| s.file_name.is_none()).map(|s| MediaStreamResource::new(s, culture)).collect(),
        media_attachments: streams.iter().filter(|s| s.file_name.is_some()).map(|s| attachment(s, item.id)).collect(),
        chapters: media.chapters.iter().map(|c| ChapterResource { name: c.name.clone(), start_position_ticks: (c.start_seconds * TICKS as f64) as i64 }).collect(),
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
const LANGUAGES: &[(&str, &str, &str)] = &[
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
fn language_name(code: &str, culture: &str) -> String {
    let french = culture.split('-').next() == Some("fr");
    match LANGUAGES.iter().find(|(codes, _, _)| codes.split(' ').any(|c| c == code)) {
        Some((_, fr, en)) => (if french { fr } else { en }).to_string(),
        None => code.to_owned(),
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
                let flags = [s.is_default, s.is_forced].into_iter().zip(["Default", "Forced"]).filter(|(on, _)| *on).map(|(_, f)| f);
                [base].into_iter().chain(s.language.as_deref().map(|code| language_name(code, culture))).chain(flags.map(String::from)).collect::<Vec<_>>().join(" - ")
            }
        };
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
            is_hearing_impaired: s.is_hearing_impaired,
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
            is_interlaced: s.is_interlaced,
            path: s.path.clone(),
            is_avc: s.codec.as_deref() == Some("h264"),
            display_title: title,
            is_text_subtitle_stream: text,
            supports_external_stream: text,
            video_range: if hdr { "HDR" } else { "SDR" },
            video_range_type: match s.color_transfer.as_deref() { Some("smpte2084") => "HDR10", Some("arib-std-b67") => "HLG", _ => "SDR" },
            delivery_method: None,
            delivery_url: None,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserResource<'a> {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub name: &'a str,
    pub server_id: &'a str,
    pub has_password: bool,
    pub has_configured_password: bool,
    pub last_login_date: Option<String>,
    pub last_activity_date: Option<String>,
    pub configuration: Value,
    pub policy: Value,
    pub enable_auto_login: bool,
    pub has_configured_easy_password: bool,
    pub primary_image_tag: Option<String>,
}

const CONFIGURATION: &str = r#"{"play_default_audio_track": true, "subtitle_language_preference": "", "display_missing_episodes": false,
    "grouped_folders": [], "subtitle_mode": "Default", "display_collections_view": false, "enable_local_password": false, "ordered_views": [],
    "latest_items_excludes": [], "my_media_excludes": [], "hide_played_in_latest": true, "remember_audio_selections": true,
    "remember_subtitle_selections": true, "enable_next_episode_auto_play": true}"#;

const POLICY: &str = r#"{"is_hidden": true, "enable_collection_management": false, "enable_subtitle_management": false, "enable_lyric_management": false,
    "blocked_tags": [], "allowed_tags": [], "enable_user_preference_access": true, "access_schedules": [], "block_unrated_items": [],
    "enable_remote_control_of_other_users": false, "enable_shared_device_control": true, "enable_remote_access": true, "enable_live_tv_management": false,
    "enable_live_tv_access": false, "enable_media_playback": true, "enable_audio_playback_transcoding": true, "enable_video_playback_transcoding": true,
    "enable_playback_remuxing": true, "force_remote_source_transcoding": false, "enable_content_deletion": false, "enable_content_deletion_from_folders": [],
    "enable_content_downloading": true, "enable_sync_transcoding": true, "enable_media_conversion": true, "enabled_devices": [], "enable_all_devices": true,
    "enabled_channels": [], "enable_all_channels": false, "enabled_folders": [], "enable_all_folders": true, "invalid_login_attempt_count": 0,
    "login_attempts_before_lockout": -1, "max_active_sessions": 0, "enable_public_sharing": false, "blocked_media_folders": [], "blocked_channels": [],
    "remote_client_bitrate_limit": 0, "authentication_provider_id": "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider",
    "password_reset_provider_id": "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider", "sync_play_access": "CreateAndJoinGroups"}"#;

/// Jellyfin's defaults, overridden by what is stored (keys normalized to snake_case).
fn with_defaults(defaults: &str, stored: &Option<Value>) -> Value {
    let mut out: Map<String, Value> = serde_json::from_str(defaults).expect("valid defaults");
    for (key, value) in stored.as_ref().and_then(Value::as_object).into_iter().flatten() {
        out.insert(crate::jellyfin::case::snake(key), value.clone());
    }
    Value::Object(out)
}

/// The user's policy with Jellyfin's defaults filled in.
pub fn policy(user: &User) -> Value {
    with_defaults(POLICY, &user.policy)
}

impl<'a> UserResource<'a> {
    pub fn new(user: &'a User, server_id: &'a str) -> Self {
        let mut policy = with_defaults(POLICY, &user.policy);
        policy["is_administrator"] = user.is_admin.into();
        policy["is_disabled"] = user.is_disabled.into();
        Self {
            id: user.id,
            name: &user.name,
            server_id,
            has_password: true,
            has_configured_password: true,
            last_login_date: user.last_login_at.map(|t| t.to_string()),
            last_activity_date: user.last_activity_at.map(|t| t.to_string()),
            configuration: with_defaults(CONFIGURATION, &user.configuration),
            policy,
            enable_auto_login: false,
            has_configured_easy_password: false,
            primary_image_tag: user.image.as_ref().and_then(as_image).as_ref().map(image_tag),
        }
    }
}
