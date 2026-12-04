//! Imports a Jellyfin 10.11 database into our tables. Mapping rules: `docs/IMPORT.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use laravel::console::{Console, command};
use laravel::db::{self, Values, col, values};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::services::Jellyfin;
use crate::jellyfin::auth::hash;
use crate::models::{Chapter, Image, Media, MediaStream};

const BATCH: usize = 500;
const TICKS: f64 = 10_000_000.0;
const TABLES: [&str; 10] = ["collection_item", "user_item", "devices", "users", "item_person", "genre_item", "people", "genres", "items", "libraries"];
const IMAGE_TYPES: [&str; 13] = ["Primary", "Art", "Backdrop", "Banner", "Logo", "Thumb", "Disc", "Box", "Screenshot", "Menu", "Chapter", "BoxRear", "Profile"];
const STREAM_TYPES: [&str; 6] = ["Audio", "Video", "Subtitle", "EmbeddedImage", "Data", "Lyric"];
/// Suffixes of Jellyfin's type names that we import.
const KINDS: [(&str, &str); 5] = [("Movies.Movie", "Movie"), ("TV.Series", "Series"), ("TV.Season", "Season"), ("TV.Episode", "Episode"), ("Movies.BoxSet", "BoxSet")];
const BASE_COLUMNS: [&str; 23] = [
    "Id", "Type", "Name", "SortName", "OriginalTitle", "Overview", "Tagline", "Path", "ProductionYear", "PremiereDate", "EndDate",
    "IndexNumber", "ParentIndexNumber", "RunTimeTicks", "CommunityRating", "CriticRating", "OfficialRating", "Size", "Studios", "Tags",
    "ParentId", "SeriesId", "DateCreated",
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
}

/// Empties our tables, then fills them from Jellyfin's database and its `config_dir`.
pub async fn run(config_dir: &Path) -> laravel::Result<Counts> {
    let base: Vec<Base> = db::table("BaseItems").connection("jellyfin").select(BASE_COLUMNS).get().await?;
    let libraries = libraries(config_dir, &base).await?;
    let persons: HashMap<String, Uuid> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Entities.Person"))
        .filter_map(|b| Some((b.Name.clone()?, b.Id)))
        .collect();
    let extra = extra().await?;
    let by_path: HashMap<String, Uuid> = base.iter().filter_map(|b| Some((media_rel(b.Path.as_deref()?)?.to_owned(), b.Id))).collect();
    let collection_rows = collections(&by_path).await?;
    let items: Vec<Item> = base.into_iter().filter_map(|b| item(b, &libraries, &extra)).collect();

    let ids: HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let series: HashSet<Uuid> = items.iter().filter(|i| i.kind == "Series").filter_map(|i| i.library).collect();
    let library_rows: Vec<Values> = libraries.iter().map(|l| library(l, series.contains(&l.id))).collect();
    let item_rows: Vec<Values> = items.into_iter().map(|i| i.values).collect();
    let (genre_rows, genre_item_rows) = genres(&ids).await?;
    let (person_rows, item_person_rows) = people(&ids, &persons, &extra).await?;
    let (user_rows, device_rows, user_ids) = accounts().await?;
    let user_item_rows = user_items(&ids, &user_ids).await?;

    let counts = Counts {
        libraries: library_rows.len() as u64,
        items: item_rows.len() as u64,
        genres: genre_rows.len() as u64,
        people: person_rows.len() as u64,
        users: user_rows.len() as u64,
        devices: device_rows.len() as u64,
        user_items: user_item_rows.len() as u64,
    };

    let counts = db::transaction(async move |_| {
        for table in TABLES {
            db::table(table).delete().await?;
        }
        write("libraries", library_rows).await?;
        write("items", item_rows).await?;
        write("collection_item", collection_rows).await?;
        write("genres", genre_rows).await?;
        write("genre_item", genre_item_rows).await?;
        write("people", person_rows).await?;
        write("item_person", item_person_rows).await?;
        write("users", user_rows).await?;
        write("devices", device_rows).await?;
        write("user_item", user_item_rows).await?;
        Ok(counts)
    })
    .await?;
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
    let config = laravel::config().section::<Jellyfin>().config_dir.clone();
    let counts = run(Path::new(&config)).await?;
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
#[derive(db::FromRow, Serialize)]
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
}

async fn extra() -> laravel::Result<Extra> {
    let images = group(read::<ImageRow>("BaseItemImageInfos").await?.iter().filter_map(|r| Some((r.ItemId, image(r)?))));
    let mut providers: HashMap<Uuid, BTreeMap<String, String>> = HashMap::new();
    for r in read::<ProviderRow>("BaseItemProviders").await? {
        providers.entry(r.ItemId).or_default().insert(r.ProviderId, r.ProviderValue);
    }
    let streams = db::table("MediaStreamInfos").connection("jellyfin").order_by("StreamIndex").get::<StreamRow>().await?;
    let streams = group(streams.into_iter().map(|s| (s.ItemId, stream(s))));
    let chapters = db::table("Chapters").connection("jellyfin").order_by("ChapterIndex").get::<ChapterRow>().await?;
    let chapters = group(chapters.into_iter().map(|c| (c.ItemId, Chapter { start_seconds: secs(c.StartPositionTicks), name: c.Name })));
    let series: Vec<DataRow> = db::table("BaseItems").connection("jellyfin").select(["Id", "Data"]).filter(col("Type").ends_with("TV.Series")).get().await?;
    let statuses = series.into_iter()
        .filter_map(|s| Some((s.Id, serde_json::from_str::<Value>(s.Data.as_deref()?).ok()?["Status"].as_str()?.to_owned())))
        .collect();
    Ok(Extra { images, providers, streams, chapters, statuses })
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

/// `<media>` path without its `/media/` prefix; other paths are not kept.
fn media_rel(path: &str) -> Option<&str> {
    path.strip_prefix("/media/")
}

/// A stream as JSON: snake_case keys, nulls omitted, type written as its name.
fn stream(mut s: StreamRow) -> MediaStream {
    s.Path = s.Path.as_deref().and_then(media_rel).map(str::to_owned);
    let mut value = serde_json::to_value(&s).expect("plain fields serialize");
    value["type"] = json!(STREAM_TYPES.get(s.StreamType as usize));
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
    paths: Vec<String>,
    boxsets: bool,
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
        if !paths.is_empty() || boxsets {
            libraries.push(Library { id: b.Id, name, paths, boxsets });
        }
    }
    Ok(libraries)
}

/// `<Path>` values under `/media/`, without that prefix.
fn xml_paths(xml: &str) -> Vec<String> {
    xml.split("<Path>").skip(1).filter_map(|s| s.split_once("</Path>")?.0.strip_prefix("/media/")).map(str::to_owned).collect()
}

fn library(l: &Library, tvshows: bool) -> Values {
    values! {
        id: l.id,
        name: l.name.clone(),
        kind: if l.boxsets { "boxsets" } else if tvshows { "tvshows" } else { "movies" },
        paths: json!(l.paths),
        created_at: now(),
        updated_at: now(),
    }
}

struct Item {
    id: Uuid,
    kind: &'static str,
    library: Option<Uuid>,
    values: Values,
}

fn item(b: Base, libraries: &[Library], x: &Extra) -> Option<Item> {
    let kind = KINDS.iter().find(|(suffix, _)| b.r#Type.ends_with(suffix))?.1;
    let path = b.Path.as_deref().and_then(media_rel).map(str::to_owned);
    let library = path.as_deref().and_then(|p| libraries.iter().find(|l| l.paths.iter().any(|lp| Path::new(p).starts_with(lp))));
    let library = if kind == "BoxSet" { libraries.iter().find(|l| l.boxsets) } else { library };
    let library = library.map(|l| l.id);
    let child = matches!(kind, "Season" | "Episode");
    let container = path.as_deref().and_then(|p| Path::new(p).extension()?.to_str()).map(str::to_lowercase);
    let media = matches!(kind, "Movie" | "Episode").then(|| Media {
        container,
        streams: x.streams.get(&b.Id).cloned().unwrap_or_default(),
        chapters: x.chapters.get(&b.Id).cloned().unwrap_or_default(),
        ..Default::default()
    });
    let name = b.Name.clone().unwrap_or_default();
    let sort_name = b.SortName.clone().unwrap_or_else(|| name.clone());
    let values = values! {
        id: b.Id,
        library_id: library,
        parent_id: if child { b.ParentId } else { None },
        series_id: if child { b.SeriesId } else { None },
        kind: kind,
        search_name: crate::models::Item::search_key(&name),
        name: name,
        sort_name: sort_name,
        original_title: b.OriginalTitle,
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
        size: b.Size,
        studios: list(b.Studios).map(db::Json),
        tags: list(b.Tags).map(db::Json),
        provider_ids: x.providers.get(&b.Id).cloned().map(db::Json),
        images: x.images.get(&b.Id).cloned().map(db::Json),
        media: media,
        created_at: created(b.DateCreated.as_deref()),
        updated_at: now(),
    };
    Some(Item { id: b.Id, kind, library, values })
}

/// BoxSet members: Jellyfin lists them by file path in the item's `Data` JSON.
async fn collections(by_path: &HashMap<String, Uuid>) -> laravel::Result<Vec<Values>> {
    let sets: Vec<DataRow> = db::table("BaseItems").connection("jellyfin").select(["Id", "Data"]).filter(col("Type").ends_with("Movies.BoxSet")).get().await?;
    let mut rows = Vec::new();
    for set in sets {
        let data: Value = set.Data.as_deref().and_then(|d| serde_json::from_str(d).ok()).unwrap_or_default();
        let members: HashSet<Uuid> = data["LinkedChildren"].as_array().into_iter().flatten()
            .filter_map(|c| by_path.get(media_rel(c["Path"].as_str()?)?).copied())
            .collect();
        rows.extend(members.into_iter().map(|item| values! { collection_id: set.Id, item_id: item }));
    }
    Ok(rows)
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DataRow {
    Id: Uuid,
    Data: Option<String>,
}

async fn genres(ids: &HashSet<Uuid>) -> laravel::Result<(Vec<Values>, Vec<Values>)> {
    let names: HashMap<Uuid, String> =
        read::<ItemValueRow>("ItemValues").await?.into_iter().filter(|v| v.r#Type == 2).map(|v| (v.ItemValueId, v.Value)).collect();
    let links: Vec<(Uuid, Uuid)> = read::<ItemValueMapRow>("ItemValuesMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && names.contains_key(&m.ItemValueId))
        .map(|m| (m.ItemId, m.ItemValueId))
        .collect();
    let used: HashSet<Uuid> = links.iter().map(|l| l.1).collect();
    let genres = used.iter().map(|id| values! { id: *id, name: names[id].clone() }).collect();
    let genre_items = links.iter().map(|(item, genre)| values! { genre_id: *genre, item_id: *item }).collect();
    Ok((genres, genre_items))
}

async fn people(ids: &HashSet<Uuid>, persons: &HashMap<String, Uuid>, x: &Extra) -> laravel::Result<(Vec<Values>, Vec<Values>)> {
    let peoples: HashMap<Uuid, PeopleRow> = read::<PeopleRow>("Peoples").await?.into_iter().map(|p| (p.Id, p)).collect();
    let maps: Vec<PersonMapRow> = read::<PersonMapRow>("PeopleBaseItemMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && peoples.contains_key(&m.PeopleId))
        .collect();
    let used: HashSet<Uuid> = maps.iter().map(|m| m.PeopleId).collect();
    let people = used
        .iter()
        .map(|id| {
            let p = &peoples[id];
            let images = persons.get(&p.Name).and_then(|pid| x.images.get(pid)).cloned().map(db::Json);
            values! { id: *id, name: p.Name.clone(), images: images }
        })
        .collect();
    let links = maps
        .iter()
        .map(|m| {
            values! {
                item_id: m.ItemId,
                person_id: m.PeopleId,
                kind: peoples[&m.PeopleId].PersonType.clone().unwrap_or_default(),
                role: m.Role.clone(),
                position: m.ListOrder.unwrap_or(0) as i32,
            }
        })
        .collect();
    Ok((people, links))
}

/// Users, their devices, and the set of imported user ids.
async fn accounts() -> laravel::Result<(Vec<Values>, Vec<Values>, HashSet<Uuid>)> {
    let perms: HashMap<(Uuid, i64), i64> =
        db::table("Permissions").connection("jellyfin").filter(db::col("Kind").is_in([0, 2]) & db::col("UserId").is_not_null()).get::<PermissionRow>().await?.into_iter().filter_map(|p| Some(((p.UserId?, p.Kind), p.Value))).collect();
    let users: Vec<UserRow> = read("Users").await?;
    let user_ids: HashSet<Uuid> = users.iter().map(|u| u.Id).collect();
    let now = now();
    let users = users
        .into_iter()
        .map(|u| {
            let flag = |kind| perms.get(&(u.Id, kind)) == Some(&1);
            values! {
                id: u.Id,
                name: u.Username,
                password: u.Password.unwrap_or_default(),
                is_admin: flag(0),
                is_disabled: flag(2),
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

/// One reading state per (user, item): the most recently played one wins.
async fn user_items(ids: &HashSet<Uuid>, users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let mut latest: HashMap<(Uuid, Uuid), UserDataRow> = HashMap::new();
    for d in read::<UserDataRow>("UserData").await? {
        if !ids.contains(&d.ItemId) || !users.contains(&d.UserId) {
            continue;
        }
        let key = (d.UserId, d.ItemId);
        if latest.get(&key).is_none_or(|old| d.LastPlayedDate > old.LastPlayedDate) {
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
                position_seconds: secs(d.PlaybackPositionTicks).round() as i32,
                is_favorite: d.IsFavorite,
                last_played_at: d.LastPlayedDate.as_deref().and_then(instant),
                audio_stream_index: d.AudioStreamIndex,
                subtitle_stream_index: d.SubtitleStreamIndex,
                created_at: now,
                updated_at: now,
            }
        })
        .collect())
}
