//! Jellyfin's shapes for our models: the keys are written in PascalCase here.

use std::collections::HashMap;

use laravel::str::Uuid;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::pascal::Verbatim;
use crate::models::{Item, ItemPerson, Person, User, UserItem};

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

/// Changes when the file changes, so clients can cache images by it.
pub fn image_tag(image: &Value) -> String {
    let key = format!("{}{}{}", image["disk"], image["path"], image["modified"]);
    hex::encode(&Sha256::digest(key)[..16])
}

pub fn image<'a>(item: &'a Item, kind: &str, index: usize) -> Option<&'a Value> {
    images(item).iter().filter(|i| i["type"] == kind).nth(index)
}

fn image_in<'a>(images: &'a Option<Value>, kind: &str) -> Option<&'a Value> {
    images.as_ref().and_then(Value::as_array)?.iter().find(|i| i["type"] == kind)
}

fn images(item: &Item) -> &[Value] {
    item.images.as_ref().and_then(Value::as_array).map_or(&[], Vec::as_slice)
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
    pub tags: &'a Option<Value>,
    pub studios: Vec<Value>,
    pub provider_ids: Verbatim<&'a Option<Value>>,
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
    pub trickplay: Option<Verbatim<Value>>,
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
        let streams = item.media.as_ref().and_then(|m| m["streams"].as_array());
        let parent_backdrops: Vec<String> = series.map(|s| images(s).iter().filter(|i| i["type"] == "Backdrop").map(image_tag).collect()).unwrap_or_default();
        let parent_logo = series.and_then(|s| image(s, "Logo", 0)).map(image_tag);
        let parent_thumb = series.and_then(|s| image(s, "Thumb", 0)).map(image_tag);
        let video = streams.and_then(|s| s.iter().find(|s| s["type"] == "Video"));
        let (mut image_tags, mut blur_hashes, mut backdrop_image_tags) = (Map::new(), Map::new(), Vec::new());
        for image in images(item) {
            let (kind, tag) = (image["type"].as_str().unwrap_or_default(), image_tag(image));
            if let Some(hash) = image["blurhash"].as_str() {
                blur_hashes.entry(kind).or_insert_with(|| json!({}))[&tag] = hash.into();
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
            tags: &item.tags,
            studios: item.studios.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|name| json!({ "Name": name, "Id": studio_id(name) })).collect(),
            provider_ids: Verbatim(&item.provider_ids),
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
            container: item.media.as_ref().and_then(|m| m["container"].as_str()),
            has_subtitles: streams.is_some_and(|s| s.iter().any(|s| s["type"] == "Subtitle")),
            video_type: playable.then_some("VideoFile"),
            child_count,
            recursive_item_count: None,
            people: people(item),
            image_tags,
            backdrop_image_tags,
            image_blur_hashes: Verbatim(blur_hashes),
            trickplay: crate::jellyfin::api::trickplay::info(item).map(Verbatim),
            primary_image_aspect_ratio: image(item, "Primary", 0).and_then(|p| Some(p["width"].as_f64()? / p["height"].as_f64()?)),
            location_type: "FileSystem",
            media_type: if playable { "Video" } else { "Unknown" },
            user_data: UserDataResource::new(user_data, item),
            genre_items: item.genres.try_loaded().into_iter().flatten().map(|g| json!({ "Name": g.name, "Id": g.id.simple().to_string() })).collect(),
            width: video.and_then(|v| v["width"].as_i64()),
            height: video.and_then(|v| v["height"].as_i64()),
            is_hd: video.map(|v| v["width"].as_i64().unwrap_or(0) >= 1260),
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

/// Streams are stored in snake_case at import; `playback::info` switches to HLS when needed.
pub fn media_source(item: &Item, culture: &str) -> Value {
    let media = item.media.clone().unwrap_or_default();
    let parts = media["additional_parts"].as_array().cloned().unwrap_or_default();
    json!({
        "part_count": parts.len() + 1, "additional_parts": parts,
        "protocol": "File", "id": item.id.simple().to_string(), "type": "Default", "container": media["container"], "size": item.size,
        "name": source_name(item), "is_remote": false, "run_time_ticks": item.runtime_seconds.map(ticks), "supports_direct_play": true,
        "supports_direct_stream": true, "supports_transcoding": true, "video_type": "VideoFile", "transcoding_sub_protocol": "http",
        "bitrate": media["streams"].as_array().into_iter().flatten().filter_map(|s| s["bit_rate"].as_i64()).sum::<i64>(),
        "e_tag": item.id.simple().to_string(), "gen_pts_input": false, "has_segments": false, "ignore_dts": false, "ignore_index": false,
        "is_infinite_stream": false, "read_at_native_framerate": false, "requires_closing": false, "requires_looping": false, "requires_opening": false,
        "supports_probing": true, "use_most_compatible_transcoding_profile": false,
        "default_audio_stream_index": default_stream(&media, "Audio"), "default_subtitle_stream_index": default_stream(&media, "Subtitle"),
        "media_streams": media["streams"].as_array().into_iter().flatten().filter(|s| !s["file_name"].is_string()).map(|s| stream(s, culture)).collect::<Vec<_>>(),
        "media_attachments": media["streams"].as_array().into_iter().flatten().filter(|s| s["file_name"].is_string()).map(|s| json!({
            "index": s["index"], "codec": s["codec"], "file_name": s["file_name"], "mime_type": s["mime_type"],
            "delivery_url": format!("/Videos/{0}/{0}/Attachments/{1}", item.id.simple(), s["index"]) })).collect::<Vec<_>>(),
        "chapters": media["chapters"].as_array().into_iter().flatten()
            .map(|c| json!({ "name": c["name"], "start_position_ticks": (c["start_seconds"].as_f64().unwrap_or(0.0) * TICKS as f64) as i64 }))
            .collect::<Vec<_>>(),
    })
}

/// The default track of a kind, else its first, else -1 (none).
fn default_stream(media: &Value, kind: &str) -> i64 {
    let streams: Vec<&Value> = media["streams"].as_array().into_iter().flatten().filter(|s| s["type"] == kind).collect();
    let stream = streams.iter().copied().find(|s| s["is_default"] == true).or(streams.first().copied());
    stream.and_then(|s| s["index"].as_i64()).unwrap_or(-1)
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

/// Adds the labels clients show in track menus, derived from the stored probe.
fn stream(s: &Value, culture: &str) -> Value {
    let mut s = s.clone();
    let upper = |k: &str| s[k].as_str().map(str::to_uppercase);
    let hdr = matches!(s["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67"));
    let title = match s["type"].as_str() {
        Some("Video") => {
            let res = match s["width"].as_i64().unwrap_or(0) { w if w >= 3800 => "4K", w if w >= 2500 => "1440p", w if w >= 1900 => "1080p", w if w >= 1200 => "720p", _ => "SD" };
            format!("{res} {} {}", upper("codec").unwrap_or_default(), if hdr { "HDR" } else { "SDR" })
        }
        _ => {
            let base = s["title"].as_str().map(String::from).unwrap_or_else(|| format!("{} {}", upper("codec").unwrap_or_default(), s["channel_layout"].as_str().unwrap_or_default()).trim().to_owned());
            let flags = [s["is_default"] == true, s["is_forced"] == true].into_iter().zip(["Default", "Forced"]).filter(|(on, _)| *on).map(|(_, f)| f);
            [base].into_iter().chain(s["language"].as_str().map(|code| language_name(code, culture))).chain(flags.map(String::from)).collect::<Vec<_>>().join(" - ")
        }
    };
    let text = TEXT_SUBTITLE_CODECS.contains(&s["codec"].as_str().unwrap_or_default());
    s["is_avc"] = (s["codec"] == "h264").into();
    s["display_title"] = title.into();
    s["is_text_subtitle_stream"] = text.into();
    s["supports_external_stream"] = text.into();
    s["video_range"] = (if hdr { "HDR" } else { "SDR" }).into();
    s["video_range_type"] = (match s["color_transfer"].as_str() { Some("smpte2084") => "HDR10", Some("arib-std-b67") => "HLG", _ => "SDR" }).into();
    s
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
            primary_image_tag: user.image.as_ref().map(image_tag),
        }
    }
}
