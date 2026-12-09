//! Imports a Jellyfin 10.11 database into our tables. Mapping rules: `docs/IMPORT.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use laravel::console::{Console, command};
use laravel::db::{self, Values, col, values};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::Value;

use crate::config::services::Jellyfin;
use crate::jellyfin::api::browse::name_key;
use crate::jellyfin::auth::hash;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::resources::{self, studio_id};
use crate::models::{AccessSchedule, Chapter, Image, Media, MediaStream, SeriesProgress, Trailer, UserConfiguration, UserPolicy};

mod lists;
pub(crate) mod settings;

const BATCH: usize = 500;
/// Jellyfin's `DynamicDayOfWeek` by value.
pub(crate) const DAYS: [&str; 10] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Everyday", "Weekday", "Weekend"];
const TICKS: f64 = 10_000_000.0;
const TABLES: [&str; 14] = ["name_favorites", "collection_item", "playlist_entries", "playlist_users", "display_preferences", "user_item", "devices", "users", "item_person", "genre_item", "people", "genres", "items", "libraries"];
const IMAGE_TYPES: [&str; 13] = ["Primary", "Art", "Backdrop", "Banner", "Logo", "Thumb", "Disc", "Box", "Screenshot", "Menu", "Chapter", "BoxRear", "Profile"];
const STREAM_TYPES: [&str; 6] = ["Audio", "Video", "Subtitle", "EmbeddedImage", "Data", "Lyric"];
/// Suffixes of Jellyfin's type names of the persons, studios and genres a favorite can be on, with our kind of each.
const NAME_KINDS: [(&str, &str); 4] = [("Entities.Person", "Person"), ("Entities.Studio", "Studio"), ("Entities.Genre", "Genre"), ("Audio.MusicGenre", "MusicGenre")];
/// Suffixes of Jellyfin's type names that we import.
const KINDS: [(&str, &str); 15] = [
    ("Movies.Movie", "Movie"), ("TV.Series", "Series"), ("TV.Season", "Season"), ("TV.Episode", "Episode"), ("Movies.BoxSet", "BoxSet"),
    ("Audio.MusicArtist", "MusicArtist"), ("Audio.MusicAlbum", "MusicAlbum"), ("Audio.Audio", "Audio"), ("Entities.AudioBook", "AudioBook"), ("Entities.Book", "Book"),
    ("Entities.Photo", "Photo"), ("Entities.PhotoAlbum", "PhotoAlbum"), ("Entities.MusicVideo", "MusicVideo"), ("Entities.Video", "Video"), ("Playlists.Playlist", "Playlist"),
];
/// Kinds whose Jellyfin parent we keep as ours when it is imported too.
const PARENTED: [&str; 7] = ["Season", "Episode", "MusicAlbum", "Audio", "Photo", "PhotoAlbum", "Video"];
/// Suffixes of the type names an extra can have, kept only with an owner.
const EXTRA_KINDS: [(&str, &str); 3] = [("Entities.Trailer", "Trailer"), ("Entities.Video", "Video"), ("Audio.Audio", "Audio")];
/// Jellyfin's `BaseItemExtraType`, by value.
const EXTRA_TYPES: [&str; 12] = ["Unknown", "Clip", "Trailer", "BehindTheScenes", "DeletedScene", "Interview", "Scene", "Sample", "ThemeSong", "ThemeVideo", "Featurette", "Short"];
const BASE_COLUMNS: [&str; 30] = [
    "Id", "Type", "Name", "SortName", "OriginalTitle", "Overview", "Tagline", "Path", "ProductionYear", "PremiereDate", "EndDate",
    "IndexNumber", "ParentIndexNumber", "RunTimeTicks", "CommunityRating", "CriticRating", "OfficialRating", "Size", "Studios", "Tags",
    "ParentId", "SeriesId", "DateCreated", "OwnerId", "ExtraType", "Data", "Artists", "AlbumArtists", "Album", "DateLastRefreshed",
];

#[derive(Debug)]
pub struct Counts {
    pub libraries: u64,
    pub items: u64,
    pub genres: u64,
    pub people: u64,
    pub users: u64,
    pub devices: u64,
    pub user_items: u64,
    pub playlists: u64,
    pub api_keys: u64,
    pub settings: u64,
}

/// Empties our tables, then fills them from Jellyfin's database, its data folder `config_dir` and its `settings_dir`.
pub async fn run(config_dir: &Path, settings_dir: &Path) -> laravel::Result<Counts> {
    let base: Vec<Base> = db::table("BaseItems").connection("jellyfin").select(BASE_COLUMNS).get().await?;
    let libraries = libraries(config_dir, &base).await?;
    let persons: HashMap<String, Uuid> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Entities.Person"))
        .filter_map(|b| Some((b.Name.clone()?, b.Id)))
        .collect();
    let extra = extra().await?;
    let by_path: HashMap<String, Uuid> = base.iter().filter_map(|b| Some((media_rel(b.Path.as_deref()?)?.to_owned(), b.Id))).collect();
    let linked = lists::linked(&by_path).await?;
    let named = name_kinds(&base);
    let parents: HashSet<Uuid> = base.iter().filter(|b| KINDS.iter().any(|(suffix, _)| b.r#Type.ends_with(suffix))).map(|b| b.Id).collect();
    let playlist_data: HashMap<Uuid, Value> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Playlists.Playlist"))
        .map(|b| (b.Id, b.Data.as_deref().and_then(|d| serde_json::from_str(d).ok()).unwrap_or_default()))
        .collect();
    let items: Vec<Item> = base.into_iter().filter_map(|b| item(b, &libraries, &extra, &parents)).collect();

    let ids: HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let of_kind = |kind: &str| -> HashSet<Uuid> { items.iter().filter(|i| i.kind == kind).map(|i| i.id).collect() };
    let collection_rows = lists::collection_rows(&linked, &of_kind("BoxSet"), &ids);
    let playlists = of_kind("Playlist");
    let entry_rows = lists::entry_rows(&linked, &playlists, &ids);
    let library_rows: Vec<Values> = libraries.iter().map(library).collect();
    let mut media_rows: Vec<(Uuid, Media)> = Vec::new();
    let item_rows: Vec<Values> = items.into_iter().map(|i| {
        media_rows.extend(i.media.map(|m| (i.id, m)));
        i.values
    }).collect();
    let (genre_rows, genre_item_rows, genre_ids) = genres(&ids).await?;
    let (person_rows, item_person_rows) = people(&ids, &persons, &extra).await?;
    let (user_rows, device_rows, user_ids) = accounts().await?;
    let user_item_rows = user_items(&ids, &user_ids).await?;
    let name_favorite_rows = name_favorites(&named, &persons, &genre_ids, &user_ids).await?;
    let playlist_user_rows = lists::user_rows(&playlist_data, &user_ids);
    let preference_rows = settings::display_preferences(&user_ids).await?;
    let sections = settings::sections(settings_dir).await?;

    let mut counts = Counts {
        libraries: library_rows.len() as u64,
        items: item_rows.len() as u64,
        genres: genre_rows.len() as u64,
        people: person_rows.len() as u64,
        users: user_rows.len() as u64,
        devices: device_rows.len() as u64,
        user_items: user_item_rows.len() as u64,
        playlists: playlists.len() as u64,
        api_keys: 0,
        settings: sections.len() as u64,
    };

    counts.api_keys = db::transaction(async move |_| {
        for table in TABLES {
            db::table(table).delete().await?;
        }
        write("libraries", library_rows).await?;
        write("items", item_rows).await?;
        for (id, media) in media_rows {
            let mut item = crate::models::Item::find_or_fail(id).await?;
            item.save_media(media).await?;
        }
        write("collection_item", collection_rows).await?;
        write("playlist_entries", entry_rows).await?;
        write("genres", genre_rows).await?;
        write("genre_item", genre_item_rows).await?;
        write("people", person_rows).await?;
        write("item_person", item_person_rows).await?;
        write("users", user_rows).await?;
        write("playlist_users", playlist_user_rows).await?;
        write("display_preferences", preference_rows).await?;
        write("name_favorites", name_favorite_rows).await?;
        write("devices", device_rows).await?;
        write("user_item", user_item_rows).await?;
        settings::api_keys().await
    })
    .await?;
    let disk = laravel::storage::disk("local")?;
    for (key, value) in sections {
        disk.put(&crate::jellyfin::api::dashboard::file(&key)?, serde_json::to_vec(&value)?).await?;
    }
    crate::jellyfin::episode_order::rebuild(crate::models::Item::kind.eq("Episode")).await?;
    SeriesProgress::rebuild().await?;
    crate::scan::refresh_statistics().await?;
    Ok(counts)
}

#[command("jellyfin:import")]
async fn import(
    /// Replace the users and reading state already imported.
    #[arg(long)]
    fresh: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    if !fresh && db::table("users").exists().await? {
        console.error("Users already exist; pass --fresh to replace them.");
        return Ok(1);
    }
    let config = laravel::config();
    let jellyfin = config.section::<Jellyfin>();
    let settings = if jellyfin.settings_dir.is_empty() { Path::new(&jellyfin.config_dir).join("config") } else { jellyfin.settings_dir.clone().into() };
    let counts = run(Path::new(&jellyfin.config_dir), &settings).await?;
    console.line(format!("{counts:?}"));
    Ok(0)
}

async fn read<T: db::FromRow>(table: &str) -> laravel::Result<Vec<T>> {
    db::table(table).connection("jellyfin").get().await
}

async fn write(table: &str, rows: Vec<Values>) -> laravel::Result<()> {
    for batch in rows.chunks(BATCH) {
        db::table(table).insert(batch.to_vec()).await?;
    }
    Ok(())
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct Base {
    Id: Uuid,
    r#Type: String,
    Name: Option<String>,
    SortName: Option<String>,
    OriginalTitle: Option<String>,
    Overview: Option<String>,
    Tagline: Option<String>,
    Path: Option<String>,
    ProductionYear: Option<i32>,
    PremiereDate: Option<String>,
    EndDate: Option<String>,
    IndexNumber: Option<i32>,
    ParentIndexNumber: Option<i32>,
    RunTimeTicks: Option<i64>,
    CommunityRating: Option<f64>,
    CriticRating: Option<f64>,
    OfficialRating: Option<String>,
    Size: Option<i64>,
    Studios: Option<String>,
    Tags: Option<String>,
    ParentId: Option<Uuid>,
    SeriesId: Option<Uuid>,
    DateCreated: Option<String>,
    DateLastRefreshed: Option<String>,
    OwnerId: Option<Uuid>,
    ExtraType: Option<i64>,
    Data: Option<String>,
    Artists: Option<String>,
    AlbumArtists: Option<String>,
    Album: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ImageRow {
    ItemId: Uuid,
    ImageType: i64,
    Path: String,
    Blurhash: Option<Vec<u8>>,
    Width: i64,
    Height: i64,
    DateModified: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ProviderRow {
    ItemId: Uuid,
    ProviderId: String,
    ProviderValue: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
struct StreamRow {
    #[serde(skip)]
    ItemId: Uuid,
    #[serde(rename = "index")]
    StreamIndex: i64,
    #[serde(skip)]
    StreamType: i64,
    Codec: Option<String>,
    Language: Option<String>,
    Title: Option<String>,
    IsDefault: bool,
    IsForced: bool,
    IsExternal: bool,
    IsHearingImpaired: Option<bool>,
    Channels: Option<i32>,
    ChannelLayout: Option<String>,
    BitRate: Option<i64>,
    BitDepth: Option<i32>,
    SampleRate: Option<i32>,
    Width: Option<i32>,
    Height: Option<i32>,
    AverageFrameRate: Option<f64>,
    RealFrameRate: Option<f64>,
    Profile: Option<String>,
    Level: Option<f64>,
    PixelFormat: Option<String>,
    ColorPrimaries: Option<String>,
    ColorSpace: Option<String>,
    ColorTransfer: Option<String>,
    AspectRatio: Option<String>,
    IsInterlaced: Option<bool>,
    Path: Option<String>,
    RefFrames: Option<i32>,
    TimeBase: Option<String>,
}

/// The Dolby Vision, HDR10+ and codec tag columns, read apart as the test fixture's older schema lacks them.
#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DoviRow {
    ItemId: Uuid,
    StreamIndex: i64,
    DvVersionMajor: Option<i64>,
    DvVersionMinor: Option<i64>,
    DvProfile: Option<i64>,
    DvLevel: Option<i64>,
    RpuPresentFlag: Option<i64>,
    ElPresentFlag: Option<i64>,
    BlPresentFlag: Option<i64>,
    DvBlSignalCompatibilityId: Option<i64>,
    Hdr10PlusPresentFlag: Option<bool>,
    CodecTag: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ChapterRow {
    ItemId: Uuid,
    StartPositionTicks: i64,
    Name: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ItemValueRow {
    ItemValueId: Uuid,
    r#Type: i64,
    Value: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ItemValueMapRow {
    ItemId: Uuid,
    ItemValueId: Uuid,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PeopleRow {
    Id: Uuid,
    Name: String,
    PersonType: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PersonMapRow {
    ItemId: Uuid,
    PeopleId: Uuid,
    Role: String,
    ListOrder: Option<i64>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct UserRow {
    Id: Uuid,
    Username: String,
    Password: Option<String>,
    LastLoginDate: Option<String>,
    LastActivityDate: Option<String>,
    EnableUserPreferenceAccess: bool,
    InvalidLoginAttemptCount: i64,
    LoginAttemptsBeforeLockout: Option<i64>,
    MaxActiveSessions: i64,
    RemoteClientBitrateLimit: Option<i64>,
    MaxParentalRatingScore: Option<i64>,
    MaxParentalRatingSubScore: Option<i64>,
    SyncPlayAccess: i64,
    AuthenticationProviderId: String,
    PasswordResetProviderId: String,
    AudioLanguagePreference: Option<String>,
    SubtitleLanguagePreference: Option<String>,
    CastReceiverId: Option<String>,
    SubtitleMode: i64,
    PlayDefaultAudioTrack: bool,
    DisplayCollectionsView: bool,
    DisplayMissingEpisodes: bool,
    EnableLocalPassword: bool,
    HidePlayedInLatest: bool,
    RememberAudioSelections: bool,
    RememberSubtitleSelections: bool,
    EnableNextEpisodeAutoPlay: bool,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PreferenceRow {
    UserId: Option<Uuid>,
    Kind: i64,
    Value: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PermissionRow {
    UserId: Option<Uuid>,
    Kind: i64,
    Value: i64,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DeviceRow {
    UserId: Uuid,
    AccessToken: String,
    AppName: String,
    AppVersion: String,
    DeviceName: String,
    DeviceId: String,
    DateCreated: String,
    DateLastActivity: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct UserDataRow {
    ItemId: Uuid,
    UserId: Uuid,
    CustomDataKey: String,
    AudioStreamIndex: Option<i32>,
    IsFavorite: bool,
    LastPlayedDate: Option<String>,
    PlayCount: i32,
    PlaybackPositionTicks: i64,
    Played: bool,
    SubtitleStreamIndex: Option<i32>,
}

/// Jellyfin's tables keyed by item, already converted to the JSON we store.
struct Extra {
    images: HashMap<Uuid, Vec<Image>>,
    providers: HashMap<Uuid, BTreeMap<String, String>>,
    streams: HashMap<Uuid, Vec<MediaStream>>,
    chapters: HashMap<Uuid, Vec<Chapter>>,
    /// Series status (`Continuing`, `Ended`) that Jellyfin keeps in the item's `Data` JSON.
    statuses: HashMap<Uuid, String>,
    /// Remote trailers of movies and series, from the same `Data` JSON; items without any are absent.
    trailers: HashMap<Uuid, Vec<Trailer>>,
    /// A special's `AirsBeforeSeasonNumber`, `AirsAfterSeasonNumber` and `AirsBeforeEpisodeNumber`, also in `Data`.
    airs: HashMap<Uuid, [Option<i32>; 3]>,
    /// `OriginalLanguage`, a Jellyfin 12 column: empty when importing from 10.11.
    languages: HashMap<Uuid, String>,
    /// `IsLocked` items, and each item's locked `MetadataField` names (Jellyfin 12 only).
    locked: HashSet<Uuid>,
    locked_fields: HashMap<Uuid, Vec<String>>,
}

async fn extra() -> laravel::Result<Extra> {
    let images = group(read::<ImageRow>("BaseItemImageInfos").await?.iter().filter_map(|r| Some((r.ItemId, image(r)?))));
    let mut providers: HashMap<Uuid, BTreeMap<String, String>> = HashMap::new();
    for r in read::<ProviderRow>("BaseItemProviders").await? {
        providers.entry(r.ItemId).or_default().insert(r.ProviderId, r.ProviderValue);
    }
    let jellyfin = db::connection("jellyfin")?;
    let originals: HashSet<(Uuid, i64)> = if jellyfin.schema().has_column("MediaStreamInfos", "IsOriginal").await? {
        db::table("MediaStreamInfos").connection("jellyfin").select(["ItemId", "StreamIndex"]).filter(col("IsOriginal").eq(true)).get().await?.into_iter().collect()
    } else {
        HashSet::new()
    };
    let languages = if jellyfin.schema().has_column("BaseItems", "OriginalLanguage").await? {
        let rows: Vec<(Uuid, String)> = db::table("BaseItems").connection("jellyfin").select(["Id", "OriginalLanguage"]).filter(col("OriginalLanguage").is_not_null()).get().await?;
        rows.into_iter().collect()
    } else {
        HashMap::new()
    };
    let locked = if jellyfin.schema().has_column("BaseItems", "IsLocked").await? {
        let rows: Vec<Uuid> = db::table("BaseItems").connection("jellyfin").select(["Id"]).filter(col("IsLocked").eq(true)).get().await?;
        rows.into_iter().collect()
    } else {
        HashSet::new()
    };
    let mut locked_fields: HashMap<Uuid, Vec<String>> = HashMap::new();
    if jellyfin.schema().has_table("BaseItemMetadataFields").await? {
        let rows: Vec<(i64, Uuid)> = db::table("BaseItemMetadataFields").connection("jellyfin").select(["Id", "ItemId"]).get().await?;
        for (field, item) in rows {
            if let Some(name) = crate::models::Item::LOCKABLE.get(field as usize) {
                locked_fields.entry(item).or_default().push(name.to_string());
            }
        }
    }
    // Without them a Dolby Vision 5 stream reads as SDR and is copied or encoded untouched, its colours wrong.
    let mut dovi: HashMap<(Uuid, i64), DoviRow> = if jellyfin.schema().has_column("MediaStreamInfos", "DvProfile").await? {
        let columns = ["ItemId", "StreamIndex", "DvVersionMajor", "DvVersionMinor", "DvProfile", "DvLevel", "RpuPresentFlag", "ElPresentFlag", "BlPresentFlag", "DvBlSignalCompatibilityId", "Hdr10PlusPresentFlag", "CodecTag"];
        let rows: Vec<DoviRow> = db::table("MediaStreamInfos").connection("jellyfin").select(columns).get().await?;
        rows.into_iter().map(|r| ((r.ItemId, r.StreamIndex), r)).collect()
    } else {
        HashMap::new()
    };
    let streams = db::table("MediaStreamInfos").connection("jellyfin").order_by("StreamIndex").get::<StreamRow>().await?;
    let streams = group(streams.into_iter().map(|s| {
        let key = (s.ItemId, s.StreamIndex);
        let mut stream = MediaStream { is_original: originals.contains(&key), ..stream(s) };
        if let Some(d) = dovi.remove(&key) {
            stream.dv_version_major = d.DvVersionMajor;
            stream.dv_version_minor = d.DvVersionMinor;
            stream.dv_profile = d.DvProfile;
            stream.dv_level = d.DvLevel;
            stream.rpu_present_flag = d.RpuPresentFlag;
            stream.el_present_flag = d.ElPresentFlag;
            stream.bl_present_flag = d.BlPresentFlag;
            stream.dv_bl_signal_compatibility_id = d.DvBlSignalCompatibilityId;
            stream.hdr10_plus_present_flag = d.Hdr10PlusPresentFlag;
            stream.codec_tag = d.CodecTag;
        }
        (key.0, stream)
    }));
    let chapters = db::table("Chapters").connection("jellyfin").order_by("ChapterIndex").get::<ChapterRow>().await?;
    let chapters = group(chapters.into_iter().map(|c| (c.ItemId, Chapter { start_seconds: secs(c.StartPositionTicks), name: c.Name, ..Default::default() })));
    let rows: Vec<DataRow> = db::table("BaseItems").connection("jellyfin").select(["Id", "Data"])
        .filter(db::any([col("Type").ends_with("TV.Series"), col("Type").ends_with("Movies.Movie"), col("Type").ends_with("TV.Episode")])).get().await?;
    let data: Vec<(Uuid, Value)> = rows.into_iter().filter_map(|s| Some((s.Id, serde_json::from_str::<Value>(s.Data.as_deref()?).ok()?))).collect();
    let statuses = data.iter().filter_map(|(id, d)| Some((*id, d["Status"].as_str()?.to_owned()))).collect();
    let trailers = data.iter().map(|(id, d)| (*id, remote_trailers(d))).filter(|(_, t)| !t.is_empty()).collect();
    let number = |d: &Value, key: &str| d[key].as_i64().map(|n| n as i32);
    let airs = data.iter().map(|(id, d)| (*id, AIRS.map(|key| number(d, key)))).filter(|(_, a)| a.iter().any(Option::is_some)).collect();
    Ok(Extra { images, providers, streams, chapters, statuses, trailers, airs, languages, locked, locked_fields })
}

/// Where a special airs, as Jellyfin names it in an episode's `Data` JSON.
pub(crate) const AIRS: [&str; 3] = ["AirsBeforeSeasonNumber", "AirsAfterSeasonNumber", "AirsBeforeEpisodeNumber"];

/// The `RemoteTrailers` of an item's `Data` JSON; an entry without `Url` is dropped.
fn remote_trailers(data: &Value) -> Vec<Trailer> {
    data["RemoteTrailers"].as_array().into_iter().flatten().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect()
}

/// Values of each key, in row order.
fn group<T>(rows: impl IntoIterator<Item = (Uuid, T)>) -> HashMap<Uuid, Vec<T>> {
    let mut map: HashMap<Uuid, Vec<T>> = HashMap::new();
    for (id, value) in rows {
        map.entry(id).or_default().push(value);
    }
    map
}

fn image(r: &ImageRow) -> Option<Image> {
    let (disk, path) = location(&r.Path)?;
    Some(Image {
        kind: IMAGE_TYPES.get(r.ImageType as usize)?.to_string(),
        disk: disk.to_owned(),
        path,
        blurhash: r.Blurhash.as_deref().map(|b| String::from_utf8_lossy(b).into_owned()),
        width: Some(r.Width),
        height: Some(r.Height),
        modified: r.DateModified.as_deref().and_then(instant).map(|t| t.as_second()),
    })
}

/// Disk and path of a Jellyfin image file, or `None` when we don't keep it.
fn location(path: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = path.strip_prefix("/config/") {
        Some(("jellyfin", rest.to_owned()))
    } else if let Some(rest) = path.strip_prefix("%MetadataPath%/") {
        Some(("jellyfin", format!("metadata/{rest}")))
    } else if let Some(rest) = path.strip_prefix("%AppDataPath%/") {
        Some(("jellyfin", format!("data/{rest}")))
    } else {
        Some(("media", media_rel(path)?.to_owned()))
    }
}

/// A path under `JELLYFIN_MEDIA_ROOT`, without that prefix; other paths are not kept.
fn media_rel(path: &str) -> Option<&str> {
    path.strip_prefix(&super::name_id::media_root())?.strip_prefix('/')
}

/// A stream as JSON: snake_case keys, nulls omitted, type written as its name.
fn stream(mut s: StreamRow) -> MediaStream {
    s.Path = s.Path.as_deref().and_then(media_rel).map(str::to_owned);
    let mut value = serde_json::to_value(&s).expect("plain fields serialize");
    value["type"] = serde_json::to_value(STREAM_TYPES.get(s.StreamType as usize)).expect("a type name serializes");
    let fields = value.as_object().expect("struct serializes to an object");
    let fields = fields.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (super::case::snake(k), v.clone())).collect();
    serde_json::from_value(Value::Object(fields)).expect("stream fields match MediaStream")
}

fn secs(ticks: i64) -> f64 {
    ticks as f64 / TICKS
}

/// Jellyfin writes UTC dates as `2025-12-20 14:46:43.5205865`.
fn instant(text: &str) -> Option<Timestamp> {
    format!("{}Z", text.replace(' ', "T")).parse().ok()
}

fn created(text: Option<&str>) -> Timestamp {
    text.and_then(instant).unwrap_or_else(now)
}

fn now() -> Timestamp {
    laravel::now().timestamp()
}

fn date(text: &str) -> Option<Date> {
    text.get(..10)?.parse().ok()
}

/// `a|b|c` as a JSON array, `null` when empty.
fn list(text: Option<String>) -> Option<Vec<String>> {
    let items: Vec<String> = text?.split('|').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    (!items.is_empty()).then_some(items)
}

struct Library {
    id: Uuid,
    name: String,
    kind: &'static str,
    paths: Vec<String>,
    options: Value,
}

async fn libraries(config_dir: &Path, base: &[Base]) -> laravel::Result<Vec<Library>> {
    let mut libraries = Vec::new();
    for b in base.iter().filter(|b| b.r#Type.ends_with("Entities.CollectionFolder")) {
        let name = b.Name.clone().unwrap_or_default();
        let file = config_dir.join("root/default").join(&name).join("options.xml");
        let xml = match tokio::fs::read_to_string(&file).await {
            Ok(xml) => xml,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let paths = xml_paths(&xml);
        let boxsets = xml.contains("%AppDataPath%/collections");
        let kind = if boxsets { "boxsets" } else { collection_type(&config_dir.join("root/default").join(&name)).await? };
        let defaults = serde_json::to_value(crate::jellyfin::configuration::LibraryOptions::default())?;
        let mut options = crate::xml::tree(&xml).map_or(Value::Null, |root| settings::xml_value(&root, Some(&defaults)));
        // Paths are the library's own column, as `POST /Library/VirtualFolders` keeps them.
        if let Value::Object(o) = &mut options {
            o.remove("PathInfos");
        }
        serde_json::from_value::<crate::jellyfin::configuration::LibraryOptions>(options.clone())?;
        if !paths.is_empty() || boxsets {
            libraries.push(Library { id: b.Id, name, kind, paths, options });
        }
    }
    Ok(libraries)
}

/// `<Path>` values under `JELLYFIN_MEDIA_ROOT`, without that prefix.
fn xml_paths(xml: &str) -> Vec<String> {
    xml.split("<Path>").skip(1).filter_map(|s| media_rel(s.split_once("</Path>")?.0)).map(str::to_owned).collect()
}

/// The library's kind, named by its `<type>.collection` file; a library with none is mixed.
async fn collection_type(dir: &Path) -> laravel::Result<&'static str> {
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(e) = entries.next_entry().await? {
        let name = e.file_name();
        match name.to_str().and_then(|n| n.strip_suffix(".collection")) {
            Some("tvshows") => return Ok("tvshows"),
            Some("music") => return Ok("music"),
            Some("books") => return Ok("books"),
            Some("homevideos") => return Ok("photos"),
            Some("boxsets") => return Ok("boxsets"),
            Some("musicvideos") => return Ok("musicvideos"),
            Some("movies") => return Ok("movies"),
            _ => {}
        }
    }
    Ok("mixed")
}

fn library(l: &Library) -> Values {
    values! {
        id: l.id,
        name: l.name.clone(),
        kind: l.kind,
        paths: db::Json(l.paths.clone()),
        options: (!l.options.is_null()).then(|| l.options.clone()),
        created_at: now(),
        updated_at: now(),
    }
}

struct Item {
    id: Uuid,
    kind: &'static str,
    values: Values,
    media: Option<Media>,
}

fn item(b: Base, libraries: &[Library], x: &Extra, parents: &HashSet<Uuid>) -> Option<Item> {
    let extra_type = b.OwnerId.and(b.ExtraType).and_then(|t| EXTRA_TYPES.get(usize::try_from(t).ok()?)).copied();
    let extra_kinds = extra_type.map_or(&[][..], |_| &EXTRA_KINDS[..]);
    let kind = KINDS.iter().chain(extra_kinds).find(|(suffix, _)| b.r#Type.ends_with(suffix))?.1;
    let path = b.Path.as_deref().and_then(media_rel).map(str::to_owned);
    let library = path.as_deref().and_then(|p| libraries.iter().find(|l| l.paths.iter().any(|lp| Path::new(p).starts_with(lp))));
    let library = if kind == "BoxSet" { libraries.iter().find(|l| l.kind == "boxsets") } else { library };
    let library = library.map(|l| l.id);
    // Artists Jellyfin made from tags live under its metadata folder; our scan names them from the files again.
    if kind == "MusicArtist" && path.is_none() {
        return None;
    }
    let child = matches!(kind, "Season" | "Episode");
    let parent = b.ParentId.filter(|p| PARENTED.contains(&kind) && extra_type.is_none() && parents.contains(p));
    let open_access = kind == "Playlist" && b.Data.as_deref().and_then(|d| serde_json::from_str::<Value>(d).ok()).is_some_and(|d| d["OpenAccess"] == true);
    let container = path.as_deref().and_then(|p| Path::new(p).extension()?.to_str()).map(str::to_lowercase);
    let media = matches!(kind, "Movie" | "Episode" | "Trailer" | "Video" | "Audio" | "AudioBook" | "MusicVideo").then(|| Media {
        container,
        streams: x.streams.get(&b.Id).cloned().unwrap_or_default(),
        chapters: x.chapters.get(&b.Id).cloned().unwrap_or_default(),
        ..Default::default()
    });
    let name = b.Name.clone().unwrap_or_default();
    let sort_name = b.SortName.clone().unwrap_or_else(|| name.clone());
    let tags = list(b.Tags);
    let values = values! {
        id: b.Id,
        library_id: library,
        parent_id: parent,
        series_id: if child { b.SeriesId } else { None },
        owner_id: extra_type.and(b.OwnerId),
        extra_type: extra_type,
        kind: kind,
        search_name: crate::models::Item::search_key(&name),
        name: name,
        sort_name: sort_name,
        original_title: b.OriginalTitle,
        original_language: x.languages.get(&b.Id).cloned(),
        lock_data: x.locked.contains(&b.Id),
        locked_fields: x.locked_fields.get(&b.Id).cloned().map(db::Json),
        overview: b.Overview,
        tagline: b.Tagline,
        path: path,
        year: b.ProductionYear,
        premiere_date: b.PremiereDate.as_deref().and_then(date),
        end_date: b.EndDate.as_deref().and_then(date),
        index_number: b.IndexNumber,
        parent_index_number: b.ParentIndexNumber,
        runtime_seconds: b.RunTimeTicks.map(|t| secs(t).round() as i32),
        community_rating: b.CommunityRating,
        critic_rating: b.CriticRating,
        official_rating: b.OfficialRating,
        status: x.statuses.get(&b.Id).cloned(),
        airs_before_season: x.airs.get(&b.Id).and_then(|a| a[0]),
        airs_after_season: x.airs.get(&b.Id).and_then(|a| a[1]),
        airs_before_episode: x.airs.get(&b.Id).and_then(|a| a[2]),
        size: b.Size,
        studios: list(b.Studios).map(db::Json),
        clean_tags: tags.as_deref().map(crate::models::Item::clean_tags_of),
        tags: tags.map(db::Json),
        artists: list(b.Artists).map(db::Json),
        album_artist_list: list(b.AlbumArtists).map(db::Json),
        album: b.Album,
        open_access: open_access,
        provider_ids: x.providers.get(&b.Id).cloned().map(db::Json),
        remote_trailers: x.trailers.get(&b.Id).cloned().map(db::Json),
        images: x.images.get(&b.Id).cloned().map(db::Json),
        created_at: created(b.DateCreated.as_deref()),
        refreshed_at: b.DateLastRefreshed.as_deref().and_then(instant),
        updated_at: now(),
    };
    Some(Item { id: b.Id, kind, values, media })
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DataRow {
    Id: Uuid,
    Data: Option<String>,
}

async fn genres(ids: &HashSet<Uuid>) -> laravel::Result<(Vec<Values>, Vec<Values>, HashMap<String, Uuid>)> {
    let names: HashMap<Uuid, String> =
        read::<ItemValueRow>("ItemValues").await?.into_iter().filter(|v| v.r#Type == 2).map(|v| (v.ItemValueId, v.Value)).collect();
    let links: Vec<(Uuid, Uuid)> = read::<ItemValueMapRow>("ItemValuesMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && names.contains_key(&m.ItemValueId))
        .map(|m| (m.ItemId, m.ItemValueId))
        .collect();
    // Jellyfin's Genre items carry the id clients know, not the ItemValues row; names differing in case share it.
    let id_of = |value: &Uuid| name_id("Genre", &names[value]);
    let by_name: HashMap<String, Uuid> = links.iter().map(|l| (names[&l.1].clone(), id_of(&l.1))).collect();
    let mut seen = HashSet::new();
    let genres = by_name.iter().filter(|(_, id)| seen.insert(**id)).map(|(name, id)| values! { id: *id, name: name.clone() }).collect();
    let pairs: HashSet<(Uuid, Uuid)> = links.iter().map(|(item, value)| (*item, id_of(value))).collect();
    let genre_items = pairs.into_iter().map(|(item, genre)| values! { genre_id: genre, item_id: item }).collect();
    Ok((genres, genre_items, by_name))
}

/// The person, studio and genre items of Jellyfin, by id, with our kind of each and its name.
fn name_kinds(base: &[Base]) -> HashMap<Uuid, (&'static str, String)> {
    base.iter()
        .filter_map(|b| {
            let (_, kind) = NAME_KINDS.iter().find(|(suffix, _)| b.r#Type.ends_with(suffix))?;
            Some((b.Id, (*kind, b.Name.clone()?)))
        })
        .collect()
}

/// Favorites on persons, studios and genres, one per user and name. Jellyfin keys them by item, we by name id: a person
/// is matched by its lowercased ASCII name as in `people()`, a genre by name; the ones with no match are left out.
async fn name_favorites(named: &HashMap<Uuid, (&'static str, String)>, persons: &HashMap<String, Uuid>, genres: &HashMap<String, Uuid>, users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let persons: HashMap<String, Uuid> = persons.iter().map(|(name, id)| (name.to_ascii_lowercase(), *id)).collect();
    let mut rows: HashMap<(Uuid, String), Values> = HashMap::new();
    let now = now();
    for d in read::<UserDataRow>("UserData").await? {
        let Some((kind, name)) = named.get(&d.ItemId).filter(|_| d.IsFavorite && users.contains(&d.UserId)) else { continue };
        let name_id = match *kind {
            "Studio" => Some(studio_id(name)),
            "Person" => persons.get(&name.to_ascii_lowercase()).map(|id| id.simple().to_string()),
            _ => genres.get(name).map(|id| id.simple().to_string()),
        };
        let Some(name_id) = name_id else { continue };
        let data_key = if d.CustomDataKey.is_empty() { name_key(kind, name) } else { d.CustomDataKey.clone() };
        rows.entry((d.UserId, name_id.clone())).or_insert_with(|| values! { user_id: d.UserId, name_id: name_id, data_key: data_key, created_at: now, updated_at: now });
    }
    Ok(rows.into_values().collect())
}

async fn people(ids: &HashSet<Uuid>, persons: &HashMap<String, Uuid>, x: &Extra) -> laravel::Result<(Vec<Values>, Vec<Values>)> {
    let peoples: HashMap<Uuid, PeopleRow> = read::<PeopleRow>("Peoples").await?.into_iter().map(|p| (p.Id, p)).collect();
    let maps: Vec<PersonMapRow> = read::<PersonMapRow>("PeopleBaseItemMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && peoples.contains_key(&m.PeopleId))
        .collect();
    // Jellyfin keeps a row per name and credit type; /Persons hands back one per lowercased name, the lowest row's, under
    // the id of the Person item of that name, credited or not (SQL lower(): ASCII only).
    let mut lowest: HashMap<String, Uuid> = HashMap::new();
    let uncredited = peoples.values().filter(|p| persons.contains_key(&p.Name)).map(|p| p.Id);
    for id in maps.iter().map(|m| m.PeopleId).chain(uncredited) {
        let row = lowest.entry(peoples[&id].Name.to_ascii_lowercase()).or_insert(id);
        *row = (*row).min(id);
    }
    // The Person item is found by a case-insensitive id (EnableNormalizedItemByNameIds, on by default) and lends its name.
    let items: HashMap<String, (Uuid, &String)> = persons.iter().map(|(name, id)| (name.to_lowercase(), (*id, name))).collect();
    let item_of = |name: &str| items.get(&name.to_lowercase()).copied();
    let person_of = |row: Uuid| {
        let first = &peoples[&lowest[&peoples[&row].Name.to_ascii_lowercase()]];
        item_of(&first.Name).map_or_else(|| name_id("Person", &first.Name), |(id, _)| id)
    };
    let people = lowest
        .values()
        .map(|id| {
            let row = &peoples[id].Name;
            let item = item_of(row);
            let images = item.and_then(|(pid, _)| x.images.get(&pid)).cloned().map(db::Json);
            let name = item.map_or(row, |(_, name)| name);
            values! { id: person_of(*id), name: name.clone(), sort_name: row.to_ascii_lowercase(), search_name: crate::models::Item::search_key(name), images: images }
        })
        .collect();
    let mut seen = HashSet::new();
    let links = maps
        .iter()
        .filter(|m| seen.insert((m.ItemId, person_of(m.PeopleId), peoples[&m.PeopleId].PersonType.clone(), m.Role.clone())))
        .map(|m| {
            values! {
                item_id: m.ItemId,
                person_id: person_of(m.PeopleId),
                kind: peoples[&m.PeopleId].PersonType.clone().unwrap_or_default(),
                role: m.Role.clone(),
                position: m.ListOrder.unwrap_or(0) as i32,
            }
        })
        .collect();
    Ok((people, links))
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ScheduleRow {
    Id: i64,
    UserId: Uuid,
    DayOfWeek: i64,
    StartHour: f64,
    EndHour: f64,
}

/// Jellyfin's access schedules by user; 10.11 has the table, older versions may not.
async fn access_schedules() -> laravel::Result<HashMap<Uuid, Vec<AccessSchedule>>> {
    let mut out: HashMap<Uuid, Vec<AccessSchedule>> = HashMap::new();
    let table = db::table("sqlite_master").connection("jellyfin").filter(col("type").eq("table") & col("name").eq("AccessSchedules")).exists().await?;
    if table {
        for s in read::<ScheduleRow>("AccessSchedules").await? {
            let day = DAYS.get(usize::try_from(s.DayOfWeek).unwrap_or(7)).copied().unwrap_or("Everyday");
            out.entry(s.UserId).or_default().push(AccessSchedule { id: s.Id, user_id: s.UserId.hyphenated().to_string(), day_of_week: day.to_owned(), start_hour: s.StartHour, end_hour: s.EndHour });
        }
    }
    Ok(out)
}

/// Users, their devices, and the set of imported user ids.
async fn accounts() -> laravel::Result<(Vec<Values>, Vec<Values>, HashSet<Uuid>)> {
    let perms: HashMap<(Uuid, i64), i64> =
        db::table("Permissions").connection("jellyfin").filter(db::col("UserId").is_not_null()).get::<PermissionRow>().await?.into_iter().filter_map(|p| Some(((p.UserId?, p.Kind), p.Value))).collect();
    let prefs: HashMap<(Uuid, i64), String> =
        db::table("Preferences").connection("jellyfin").filter(db::col("UserId").is_not_null()).get::<PreferenceRow>().await?.into_iter().filter_map(|p| Some(((p.UserId?, p.Kind), p.Value))).collect();
    let users: Vec<UserRow> = read("Users").await?;
    let user_ids: HashSet<Uuid> = users.iter().map(|u| u.Id).collect();
    let mut schedules = access_schedules().await?;
    let now = now();
    let users = users
        .into_iter()
        .map(|u| {
            let flag = |kind| perms.get(&(u.Id, kind)) == Some(&1);
            let policy = policy(&u, |kind, default| perms.get(&(u.Id, kind)).map_or(default, |v| *v == 1), |kind| preference(prefs.get(&(u.Id, kind))), schedules.remove(&u.Id).unwrap_or_default());
            let configuration = configuration(&u, |kind| preference(prefs.get(&(u.Id, kind))));
            values! {
                id: u.Id,
                name: u.Username,
                jellyfin_password: u.Password.clone(),
                password: u.Password.unwrap_or_default(),
                is_admin: flag(0),
                is_disabled: flag(2),
                policy: db::Json(policy),
                configuration: db::Json(configuration),
                last_login_at: u.LastLoginDate.as_deref().and_then(instant),
                last_activity_at: u.LastActivityDate.as_deref().and_then(instant),
                created_at: now,
                updated_at: now,
            }
        })
        .collect();
    let devices = read::<DeviceRow>("Devices")
        .await?
        .into_iter()
        .filter(|d| !d.AccessToken.is_empty() && user_ids.contains(&d.UserId))
        .map(|d| {
            values! {
                user_id: d.UserId,
                access_token: hash(&d.AccessToken),
                device_id: d.DeviceId,
                device_name: d.DeviceName,
                app_name: d.AppName,
                app_version: d.AppVersion,
                last_activity_at: instant(&d.DateLastActivity),
                created_at: created(Some(&d.DateCreated)),
                updated_at: now,
            }
        })
        .collect();
    Ok((users, devices, user_ids))
}

/// One reading state per (user, item). Jellyfin reads the row under the item's first key that has one, provider
/// keys (TMDb, TVDB, IMDb, with an episode's suffix) before the item id, so those win, then the most recently played.
async fn user_items(ids: &HashSet<Uuid>, users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let mut latest: HashMap<(Uuid, Uuid), UserDataRow> = HashMap::new();
    for d in read::<UserDataRow>("UserData").await? {
        if !ids.contains(&d.ItemId) || !users.contains(&d.UserId) {
            continue;
        }
        let key = (d.UserId, d.ItemId);
        let rank = |k: &str| if k.is_empty() || Uuid::parse_str(k).is_ok() { 2 } else if k.bytes().all(|b| b.is_ascii_digit()) { 0 } else { 1 };
        if latest.get(&key).is_none_or(|old| (rank(&d.CustomDataKey), std::cmp::Reverse(&d.LastPlayedDate)) < (rank(&old.CustomDataKey), std::cmp::Reverse(&old.LastPlayedDate))) {
            latest.insert(key, d);
        }
    }
    let now = now();
    Ok(latest
        .into_values()
        .map(|d| {
            values! {
                user_id: d.UserId,
                item_id: d.ItemId,
                played: d.Played,
                play_count: d.PlayCount,
                position_ms: d.PlaybackPositionTicks / 10_000,
                is_favorite: d.IsFavorite,
                last_played_at: d.LastPlayedDate.as_deref().and_then(instant),
                audio_stream_index: d.AudioStreamIndex,
                subtitle_stream_index: d.SubtitleStreamIndex,
                data_key: Some(d.CustomDataKey).filter(|k| !k.is_empty()),
                created_at: now,
                updated_at: now,
            }
        })
        .collect())
}

/// Jellyfin's `UserPolicy` of `u`, from its `Permissions` (by `PermissionKind`) and `Preferences` (by `PreferenceKind`) rows.
fn policy(u: &UserRow, flag: impl Fn(i64, bool) -> bool, list: impl Fn(i64) -> Vec<String>, schedules: Vec<AccessSchedule>) -> UserPolicy {
    let d = UserPolicy::default();
    UserPolicy {
        access_schedules: schedules,
        is_administrator: flag(0, false),
        is_hidden: flag(1, d.is_hidden),
        is_disabled: flag(2, false),
        enable_shared_device_control: flag(3, d.enable_shared_device_control),
        enable_remote_access: flag(4, d.enable_remote_access),
        enable_live_tv_management: flag(5, d.enable_live_tv_management),
        enable_live_tv_access: flag(6, d.enable_live_tv_access),
        enable_media_playback: flag(7, d.enable_media_playback),
        enable_audio_playback_transcoding: flag(8, d.enable_audio_playback_transcoding),
        enable_video_playback_transcoding: flag(9, d.enable_video_playback_transcoding),
        enable_content_deletion: flag(10, d.enable_content_deletion),
        enable_content_downloading: flag(11, d.enable_content_downloading),
        enable_sync_transcoding: flag(12, d.enable_sync_transcoding),
        enable_media_conversion: flag(13, d.enable_media_conversion),
        enable_all_devices: flag(14, d.enable_all_devices),
        enable_all_channels: flag(15, d.enable_all_channels),
        enable_all_folders: flag(16, d.enable_all_folders),
        enable_public_sharing: flag(17, d.enable_public_sharing),
        enable_remote_control_of_other_users: flag(18, d.enable_remote_control_of_other_users),
        enable_playback_remuxing: flag(19, d.enable_playback_remuxing),
        force_remote_source_transcoding: flag(20, d.force_remote_source_transcoding),
        enable_collection_management: flag(21, d.enable_collection_management),
        enable_subtitle_management: flag(22, d.enable_subtitle_management),
        enable_lyric_management: flag(23, d.enable_lyric_management),
        blocked_tags: list(0),
        blocked_channels: list(1),
        blocked_media_folders: list(2),
        enabled_devices: list(3),
        enabled_channels: list(4),
        enabled_folders: list(5),
        enable_content_deletion_from_folders: list(6),
        block_unrated_items: list(10),
        allowed_tags: list(12),
        enable_user_preference_access: u.EnableUserPreferenceAccess,
        invalid_login_attempt_count: u.InvalidLoginAttemptCount,
        login_attempts_before_lockout: u.LoginAttemptsBeforeLockout.unwrap_or(-1),
        max_active_sessions: u.MaxActiveSessions,
        remote_client_bitrate_limit: u.RemoteClientBitrateLimit.unwrap_or(0),
        max_parental_rating: u.MaxParentalRatingScore.map(|v| v as i32),
        max_parental_sub_rating: u.MaxParentalRatingSubScore.map(|v| v as i32),
        sync_play_access: ["CreateAndJoinGroups", "JoinGroups", "None"].get(u.SyncPlayAccess as usize).unwrap_or(&"CreateAndJoinGroups").to_string(),
        authentication_provider_id: u.AuthenticationProviderId.clone(),
        password_reset_provider_id: u.PasswordResetProviderId.clone(),
        ..d
    }
}

/// Jellyfin's `UserConfiguration` of `u`, from its columns and its `Preferences` rows.
fn configuration(u: &UserRow, list: impl Fn(i64) -> Vec<String>) -> UserConfiguration {
    UserConfiguration {
        play_default_audio_track: u.PlayDefaultAudioTrack,
        subtitle_language_preference: u.SubtitleLanguagePreference.clone(),
        display_missing_episodes: u.DisplayMissingEpisodes,
        grouped_folders: list(9),
        subtitle_mode: ["Default", "Always", "OnlyForced", "None", "Smart"].get(u.SubtitleMode as usize).unwrap_or(&"Default").to_string(),
        display_collections_view: u.DisplayCollectionsView,
        enable_local_password: u.EnableLocalPassword,
        ordered_views: list(11),
        latest_items_excludes: list(7),
        my_media_excludes: list(8),
        hide_played_in_latest: u.HidePlayedInLatest,
        remember_audio_selections: u.RememberAudioSelections,
        remember_subtitle_selections: u.RememberSubtitleSelections,
        enable_next_episode_auto_play: u.EnableNextEpisodeAutoPlay,
        audio_language_preference: u.AudioLanguagePreference.clone(),
        // Jellyfin falls back to its first receiver for an unknown id.
        cast_receiver_id: Some(u.CastReceiverId.clone().filter(|c| c == "6F511C87").unwrap_or_else(|| "F007D354".into())),
        ..UserConfiguration::default()
    }
}

/// A preference value as Jellyfin stores it: comma-separated, ids with dashes; the API sends ids without.
fn preference(value: Option<&String>) -> Vec<String> {
    value.map_or_else(Vec::new, |v| resources::csv(v).iter().map(|x| Uuid::parse_str(x).map_or_else(|_| x.to_string(), |id| id.simple().to_string())).collect())
}
