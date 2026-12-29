//! Jellyfin's shapes for our models: the keys are written in PascalCase here.

use std::borrow::Cow;
use std::collections::HashMap;

use laravel::db;
use laravel::time::ToSpan;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::server::Server;
use crate::extensions;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::shape::Shape;
pub use crate::jellyfin::media_stream::MediaStreamJson;
pub(crate) use crate::jellyfin::media_stream::LANGUAGES;
use crate::models::{Image, Item, ItemPerson, Media, MediaStream, Person, UserItem};

pub const TICKS: i64 = 10_000_000;
pub(crate) use crate::models::TEXT_SUBTITLE_CODECS;
pub use crate::models::wire::{id, opt_f32, opt_id};
pub use crate::models::policy;

/// Jellyfin sends ids with or without dashes, in any case.
pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

/// A comma-separated list: its trimmed, non-empty entries.
pub fn csv(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// A comma-separated list of ids; the entries that are not ids are left out.
pub fn csv_ids(s: &str) -> Vec<Uuid> {
    s.split(',').filter_map(parse_id).collect()
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalUrl {
    pub name: Cow<'static, str>,
    pub url: String,
}

/// The IMDb and TMDB pages Jellyfin links for an item's own provider ids (seasons and episodes need their series, left out), then the ones enabled extensions declare.
pub(crate) fn external_urls(item: &Item) -> Vec<ExternalUrl> {
    let ids = item.provider_ids.as_deref();
    let id = |key: &str| ids.and_then(|ids| ids.get(key));
    let imdb = id("Imdb").filter(|_| item.kind != "Season").map(|i| ExternalUrl { name: "IMDb".into(), url: format!("https://www.imdb.com/title/{i}") });
    let tmdb = match item.kind.as_str() {
        "Movie" => Some("movie"),
        "Series" => Some("tv"),
        "BoxSet" => Some("collection"),
        _ => None,
    };
    let tmdb = tmdb.zip(id("Tmdb")).map(|(path, i)| ExternalUrl { name: "TMDB".into(), url: format!("https://www.themoviedb.org/{path}/{i}") });
    let declared = extensions::external_ids().into_iter().filter(|s| s.types.is_empty() || s.types.contains(&item.kind));
    let declared = declared.filter_map(|s| id(&s.key).map(|i| ExternalUrl { name: s.name.into(), url: s.url.replace("{id}", i) }));
    imdb.into_iter().chain(tmdb).chain(declared).collect()
}

/// The runtime in ticks: the probe's exact duration while it still rounds to the stored seconds (an NFO runtime wins), else whole seconds.
pub fn run_time_ticks(item: &Item) -> Option<i64> {
    item.runtime_seconds.map(|s| exact_ticks(item.duration_ticks, s))
}

fn exact_ticks(exact: Option<i64>, seconds: i32) -> i64 {
    exact.filter(|t| (t - ticks(seconds)).abs() <= TICKS / 2).unwrap_or_else(|| ticks(seconds))
}

/// Jellyfin ticks as milliseconds.
pub fn ms(ticks: i64) -> i64 {
    ticks / (TICKS / 1000)
}

pub fn ticks(seconds: impl Into<i64>) -> i64 {
    seconds.into() * TICKS
}

/// The server's UI culture (`UICulture` in its system settings), which names the languages of the tracks.
pub const CULTURE_KEY: &str = "jellyfin:culture";

/// The request's first `Accept-Language` tag, like Jellyfin 12's request localization, else the server's culture.
pub async fn culture(request: &laravel::prelude::Request) -> laravel::Result<String> {
    match request.header("accept-language").and_then(accepted) {
        Some(tag) => Ok(tag.to_owned()),
        None => server_culture().await,
    }
}

/// The first tag of an `Accept-Language` value, unless it is empty or `*`.
pub fn accepted(header: &str) -> Option<&str> {
    header.split([',', ';']).next().map(str::trim).filter(|t| !t.is_empty() && *t != "*")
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

/// Changes when the file changes, so clients can cache images by it. Stored at save time; rows saved before that are hashed here.
pub fn image_tag(image: &Image) -> String {
    image.tag.clone().unwrap_or_else(|| tag_of(&image.disk, &image.path, image.modified))
}

pub fn tag_of(disk: &str, path: &str, modified: Option<i64>) -> String {
    let mut key = Vec::with_capacity(disk.len() + path.len() + 24);
    // Writing two strings and a number into a Vec cannot fail.
    let _ = serde_json::to_writer(&mut key, disk).and(serde_json::to_writer(&mut key, path)).and(serde_json::to_writer(&mut key, &modified));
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
    pub(crate) backdrops: Vec<String>,
    pub(crate) logo: Option<String>,
    pub(crate) thumb: Option<String>,
    pub(crate) primary: Option<String>,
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
#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ArtistRef {
    pub name: String,
    #[serde(serialize_with = "opt_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct NameId {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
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

pub(crate) fn artist_names(item: &Item) -> &[String] {
    item.artists.as_deref().map_or(&[], Vec::as_slice)
}

/// An album's own artists, or its `artists` when the album predates `album_artist_list`.
pub(crate) fn album_artist_names(item: &Item) -> &[String] {
    item.album_artist_list.as_deref().or(item.artists.as_deref()).map_or(&[], Vec::as_slice)
}

pub(crate) fn artist_refs(names: &[String], artists: &HashMap<String, Uuid>) -> Vec<ArtistRef> {
    names.iter().map(|name| ArtistRef { name: name.clone(), id: artists.get(name).copied() }).collect()
}

pub(crate) fn people(item: &Item, primary: bool) -> Vec<PersonRef> {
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

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct UserDataResource {
    pub playback_position_ticks: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_percentage: Option<f64>,
    pub play_count: i32,
    pub is_favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub likes: Option<bool>,
    pub rating: Option<f64>,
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
    /// The data of an item the user never played nor marked.
    pub fn untouched(key: String, item_id: Uuid) -> Self {
        Self { playback_position_ticks: 0, played_percentage: None, play_count: 0, is_favorite: false, likes: None, rating: None, played: false,
            last_played_date: None, key, item_id, unplayed_item_count: None }
    }

    pub fn new(data: Option<&UserItem>, item: &Item, series: Option<&Item>) -> Self {
        let Some(data) = data else { return Self::untouched(data_key(item, series), item.id) };
        let runtime = item.runtime_seconds.filter(|r| *r > 0);
        Self {
            playback_position_ticks: data.position_ms * (TICKS / 1000),
            played_percentage: runtime.filter(|_| data.position_ms > 0).map(|r| 100.0 * data.position_ms as f64 / (1000.0 * f64::from(r))),
            play_count: data.play_count,
            is_favorite: data.is_favorite,
            likes: data.rating.map(|r| r >= 6.5),
            rating: data.rating,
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

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSourceJson {
    pub protocol: &'static str,
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: &'static str,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub name: String,
    pub is_remote: bool,
    /// The file on the server, which Jellyfin shows administrators only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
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
    pub media_streams: Vec<MediaStreamJson>,
    pub media_attachments: Vec<MediaAttachmentJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_http_headers: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcoding_container: Option<String>,
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaAttachmentJson {
    pub index: Option<i64>,
    pub codec: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub delivery_url: String,
}

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ChapterJson {
    pub name: Option<String>,
    pub start_position_ticks: i64,
    pub image_date_modified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_tag: Option<String>,
}

/// Jellyfin's DateTime.MinValue, sent where a date is unknown or never set.
pub const NEVER: &str = "0001-01-01T00:00:00.0000000Z";

/// Streams are stored in snake_case at import; `playback::info` switches to HLS when needed.
/// The probed container bitrate; for items probed before it was kept, size over runtime, else the tracks' sum.
pub fn container_bitrate(item: &Item, media: &Media) -> Option<i64> {
    let average = item.size.zip(item.runtime_seconds).filter(|(_, r)| *r > 0).map(|(size, runtime)| size * 8 / i64::from(runtime));
    let sum = media.streams.iter().filter(|s| !s.is_external).filter_map(|s| s.bit_rate).sum::<i64>();
    media.bitrate.or(average).or((sum > 0).then_some(sum)).filter(|&b| b > 0)
}

pub fn media_source(item: &Item, culture: &str) -> MediaSourceJson {
    let media = item.media_data().cloned().unwrap_or_default();
    let streams = &media.streams;
    MediaSourceJson {
        protocol: "File",
        id: item.id.simple().to_string(),
        kind: "Default",
        container: media.format.clone().or_else(|| media.container.clone()),
        size: item.size,
        name: source_name(item),
        is_remote: false,
        path: None,
        run_time_ticks: run_time_ticks(item),
        // A disc is several files: no player opens it by one URL.
        supports_direct_play: item.disc().is_none(),
        supports_direct_stream: item.disc().is_none(),
        supports_transcoding: true,
        video_type: item.video_type_name(),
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

/// `media_source` as an item's JSON gives it (`NormalizeMediaSourceContainers`): a probed list such as `mkv,webm`
/// becomes the file extension when it is in the list, else the first entry. PlaybackInfo keeps the list.
/// An item's file as the server sees it, for administrators: Jellyfin's `Path`.
pub fn server_path(item: &Item) -> Option<String> {
    let file = crate::models::disk_file("media", item.path.as_deref()?).ok()?;
    // A disc is its film's folder, as Jellyfin names it.
    let film = item.disc().and_then(|_| crate::scan::disc::folder(&file).or(Some(&file))?.parent());
    let path = film.unwrap_or(&file).to_string_lossy().into_owned();
    Some(substituted(&path, &path_substitutions()))
}

/// The dashboard's `PathSubstitutions`, from the saved section kept in memory while its file is unchanged.
fn path_substitutions() -> Vec<(String, String)> {
    let system = crate::jellyfin::access::saved("system");
    system["PathSubstitutions"].as_array().into_iter().flatten()
        .filter_map(|r| Some((r["From"].as_str()?.to_owned(), r["To"].as_str()?.to_owned())))
        .collect()
}

/// Jellyfin's `TryReplaceSubPath`: the first rule whose `From` is a whole leading part of the path wins.
fn substituted(path: &str, rules: &[(String, String)]) -> String {
    for (from, to) in rules {
        let (from, to) = (from.trim_end_matches(['/', '\\']), to.trim_end_matches(['/', '\\']));
        let Some(rest) = path.get(from.len()..).filter(|r| r.is_empty() || r.starts_with(['/', '\\'])) else { continue };
        if from.is_empty() || to.is_empty() || !path[..from.len()].eq_ignore_ascii_case(from) {
            continue;
        }
        let rest = if to.contains('\\') && !to.contains('/') {
            rest.replace('/', "\\")
        } else if to.contains('/') {
            rest.replace('\\', "/")
        } else {
            rest.to_owned()
        };
        return format!("{to}{rest}");
    }
    path.to_owned()
}

pub fn listed_media_source(item: &Item, culture: &str) -> MediaSourceJson {
    let mut source = media_source(item, culture);
    source.container = source.container.map(|c| listed_container(&c, item.path.as_deref()));
    source
}

pub fn listed_container(container: &str, path: Option<&str>) -> String {
    let list: Vec<&str> = container.split(',').collect();
    if list.len() < 2 {
        return container.to_owned();
    }
    let ext = path.and_then(|p| p.rsplit('/').next()).and_then(|f| f.rsplit_once('.')).map(|(_, e)| e);
    ext.and_then(|e| list.iter().find(|c| c.eq_ignore_ascii_case(e))).map_or(list[0], |_| ext.unwrap_or_default()).to_owned()
}

/// The tracks of a file other than its attachments, labelled in `culture`.
pub fn media_streams(media: &Media, culture: &str) -> Vec<MediaStreamJson> {
    media.streams.iter().filter(|s| s.file_name.is_none()).map(|s| MediaStreamJson::new(s, culture)).collect()
}

pub fn chapters(media: &Media) -> Vec<ChapterJson> {
    media.chapters.iter().map(|c| {
        let modified = c.image_date.and_then(|at| laravel::time::Timestamp::from_second(at).ok());
        ChapterJson {
            name: c.name.clone(),
            start_position_ticks: (c.start_seconds * TICKS as f64) as i64,
            image_date_modified: modified.map_or_else(|| NEVER.to_owned(), |at| at.strftime("%Y-%m-%dT%H:%M:%S%.7fZ").to_string()),
            image_tag: c.image_date.map(|at| at.to_string()),
        }
    })
    .collect()
}

fn attachment(s: &MediaStream, id: Uuid) -> MediaAttachmentJson {
    MediaAttachmentJson {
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

/// Names the culture of every answer in `Content-Language`, like Jellyfin 12's request localization.
#[laravel::http::middleware]
pub async fn content_language(request: laravel::prelude::Request, next: laravel::http::Next) -> laravel::prelude::Response {
    // An extension's call: its own route already went through this.
    if request.extension::<crate::extensions::InProcess>().is_some() {
        return next.run(request).await;
    }
    let culture = culture(&request).await.unwrap_or_else(|_| "en-US".to_owned());
    next.run(request).await.with_header("content-language", culture)
}

/// Lets a client count pages: `page` (from 1) and `per_page` (camelCased by `larafin_casing::rewrite`) become Jellyfin's `StartIndex` and `Limit`
/// in every list, unless the request already gives them.
#[laravel::http::middleware]
pub async fn page_numbers(mut request: laravel::prelude::Request, next: laravel::http::Next) -> laravel::prelude::Response {
    request.transform_input(page_window);
    next.run(request).await
}

fn page_window(input: &mut serde_json::Map<String, serde_json::Value>) {
    let number = |key: &str| input.get(key).and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
    let Some(per_page) = number("perPage") else { return };
    let start = number("page").map(|page| page.max(1).saturating_sub(1).saturating_mul(per_page));
    input.entry("limit").or_insert_with(|| per_page.to_string().into());
    if let Some(start) = start {
        input.entry("startIndex").or_insert_with(|| start.to_string().into());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_numbers_become_a_start_index_and_a_limit() {
        let window = |query: serde_json::Value| {
            let mut input = query.as_object().cloned().unwrap();
            super::page_window(&mut input);
            (input.get("startIndex").cloned(), input.get("limit").cloned())
        };
        let s = |v: &str| Some(serde_json::Value::from(v));
        assert_eq!(window(serde_json::json!({"page": "3", "perPage": "20"})), (s("40"), s("20")));
        assert_eq!(window(serde_json::json!({"page": "0", "perPage": "20"})), (s("0"), s("20")));
        assert_eq!(window(serde_json::json!({"perPage": "5"})), (None, s("5")));
        assert_eq!(window(serde_json::json!({"page": "2"})), (None, None));
        assert_eq!(window(serde_json::json!({"page": "2", "perPage": "5", "startIndex": "1"})), (s("1"), s("5")));
    }

    #[test]
    fn exact_ticks_replace_whole_seconds_only_when_they_agree() {
        assert_eq!(super::exact_ticks(Some(300_210_000), 30), 300_210_000);
        assert_eq!(super::exact_ticks(Some(300_210_000), 90), 900_000_000);
        assert_eq!(super::exact_ticks(None, 30), 300_000_000);
    }

    #[test]
    fn listed_container_picks_the_extension_from_a_probed_list() {
        assert_eq!(super::listed_container("mkv,webm", Some("/a/b.MKV")), "MKV");
        assert_eq!(super::listed_container("mov,mp4,m4a", Some("/a/b.avi")), "mov");
        assert_eq!(super::listed_container("mp4", Some("/a/b.mkv")), "mp4");
    }

    #[test]
    fn image_tags_keep_their_value() {
        let image = crate::models::Image { disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        let old = format!("{}{}{}", serde_json::to_string(&image.disk).unwrap(), serde_json::to_string(&image.path).unwrap(), serde_json::to_string(&image.modified).unwrap());
        assert_eq!(super::image_tag(&image), hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(old)[..16]));
    }

    #[test]
    fn substituted_paths_follow_the_first_matching_rule() {
        let rule = |from: &str, to: &str| (from.to_owned(), to.to_owned());
        let nas = [rule("/media", r"\\nas\share")];
        assert_eq!(super::substituted("/media/films/A.mkv", &nas), r"\\nas\share\films\A.mkv");
        assert_eq!(super::substituted("/MEDIA/x.mkv", &[rule("/media/", "smb://nas/m")]), "smb://nas/m/x.mkv");
        assert_eq!(super::substituted("/mediafoo/x.mkv", &[rule("/media", "/n")]), "/mediafoo/x.mkv");
        assert_eq!(super::substituted("/media", &[rule("/media", "/n")]), "/n");
        assert_eq!(super::substituted("/media/x", &[rule("", "/n"), rule("/media", "/a"), rule("/media", "/b")]), "/a/x");
        assert_eq!(super::substituted("/media/x", &[rule("/media", "")]), "/media/x");
    }
}
