//! Imports a Jellyfin 10.11 database into our tables. Mapping rules: `docs/IMPORT.md`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use laravel::console::{Console, command};
use laravel::db::{self, Values, values};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use self::data::ItemData;
use self::extras::{Extra, extras};
use self::libraries::{Library, libraries};
use crate::config::services::Jellyfin;
use crate::models::{LazyJson, Media, SeriesProgress};

mod accounts;
mod data;
mod extras;
mod libraries;
mod lists;
mod people;
pub(crate) mod settings;
mod user_data;

const BATCH: usize = 500;
/// Jellyfin's `DynamicDayOfWeek` by value.
pub(crate) const DAYS: [&str; 10] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Everyday", "Weekday", "Weekend"];
const TICKS: f64 = 10_000_000.0;
const TABLES: [&str; 16] = ["name_favorites", "channel_ratings", "collection_item", "playlist_entries", "playlist_users", "display_preferences", "user_item", "devices", "users", "item_person", "genre_item", "item_values", "people", "genres", "items", "libraries"];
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
/// Where a special airs, and the last episode of a multi-episode file, as Jellyfin names them in an episode's `Data` JSON.
pub(crate) const AIRS: [&str; 4] = ["AirsBeforeSeasonNumber", "AirsAfterSeasonNumber", "AirsBeforeEpisodeNumber", "IndexNumberEnd"];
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
    let extra = extras().await?;
    let by_path: HashMap<String, Uuid> = base.iter().filter_map(|b| Some((media_rel(b.Path.as_deref()?)?.to_owned(), b.Id))).collect();
    let linked = lists::linked(&by_path).await?;
    let named = people::name_kinds(&base);
    let parents: HashSet<Uuid> = base.iter().filter(|b| KINDS.iter().any(|(suffix, _)| b.r#Type.ends_with(suffix))).map(|b| b.Id).collect();
    let playlist_data: HashMap<Uuid, ItemData> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Playlists.Playlist"))
        .map(|b| (b.Id, ItemData::parse(b.Data.as_deref())))
        .collect();
    let items: Vec<Item> = base.into_iter().filter_map(|b| item(b, &libraries, &extra, &parents)).collect();

    let ids: HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let of_kind = |kind: &str| -> HashSet<Uuid> { items.iter().filter(|i| i.kind == kind).map(|i| i.id).collect() };
    let collection_rows = lists::collection_rows(&linked, &of_kind("BoxSet"), &ids);
    let playlists = of_kind("Playlist");
    let entry_rows = lists::entry_rows(&linked, &playlists, &ids);
    let library_rows: Vec<Values> = libraries.iter().map(libraries::library).collect();
    let mut media_rows: Vec<(Uuid, Media)> = Vec::new();
    let mut value_rows: Vec<Values> = Vec::new();
    let item_rows: Vec<Values> = items.into_iter().map(|i| {
        media_rows.extend(i.media.map(|m| (i.id, m)));
        value_rows.extend(i.value_rows);
        i.values
    }).collect();
    let (genre_rows, genre_item_rows, genre_ids) = people::genres(&ids).await?;
    let (person_rows, item_person_rows) = people::people(&ids, &persons, &extra).await?;
    let (user_rows, device_rows, user_ids) = accounts::accounts().await?;
    let user_item_rows = user_data::user_items(&ids, &user_ids).await?;
    let name_favorite_rows = user_data::name_favorites(&named, &persons, &genre_ids, &user_ids).await?;
    let channel_rating_rows = user_data::channel_ratings(&user_ids).await?;
    let playlist_user_rows = lists::user_rows(&playlist_data, &user_ids);
    let preference_rows = settings::display_preferences(&user_ids).await?;
    let sections = settings::sections(settings_dir).await?;
    people::named_images(config_dir, genre_ids.keys().cloned().collect()).await?;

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
        write("item_values", value_rows).await?;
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
        write("channel_ratings", channel_rating_rows).await?;
        settings::api_keys().await
    })
    .await?;
    // The raw writes above fire no model event, so the index takes the imported items, sets and people here.
    crate::models::Item::rebuild_inherited().await?;
    crate::models::Item::rebuild_languages().await?;
    laravel::search::sync(crate::models::Item::query()).await?;
    crate::jellyfin::auth::forget();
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
    #[arg(long, help = "Replace the users and reading state already imported.")]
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
    // The clients know the server by Jellyfin's ServerId: a new one makes them sign in again.
    if let Some(id) = crate::config::server::jellyfin_id(Path::new(&jellyfin.config_dir))
        && id != crate::config::server::server_id()
    {
        crate::config::server::keep_id(&id)?;
        console.line(format!("ServerId kept from Jellyfin: {id}. If SERVER_ID is set in the environment or .env, set it to this value."));
    }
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

/// A path under `JELLYFIN_MEDIA_ROOT`, without that prefix; other paths are not kept.
fn media_rel(path: &str) -> Option<&str> {
    path.strip_prefix(&super::name_id::media_root())?.strip_prefix('/')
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

struct Item {
    id: Uuid,
    kind: &'static str,
    values: Values,
    media: Option<Media>,
    value_rows: Vec<Values>,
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
    let open_access = kind == "Playlist" && ItemData::parse(b.Data.as_deref()).open_access == Some(true);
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
    let studios = list(b.Studios);
    let value_rows = [("tag", &tags), ("studio", &studios)].into_iter()
        .flat_map(|(kind, list)| list.iter().flatten().map(move |value| values! { item_id: b.Id, kind: kind, value: value.clone() }))
        .collect();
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
        locked_fields: x.locked_fields.get(&b.Id).cloned().map(LazyJson::from),
        overview: b.Overview,
        tagline: b.Tagline,
        path: path,
        year: b.ProductionYear,
        premiere_date: b.PremiereDate.as_deref().and_then(date),
        end_date: b.EndDate.as_deref().and_then(date),
        index_number: b.IndexNumber,
        index_number_end: x.airs.get(&b.Id).and_then(|a| a[3]),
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
        studios: studios.map(LazyJson::from),
        clean_tags: tags.as_deref().map(crate::models::Item::clean_tags_of),
        tags: tags.map(LazyJson::from),
        artists: list(b.Artists).map(LazyJson::from),
        album_artist_list: list(b.AlbumArtists).map(LazyJson::from),
        album: b.Album,
        open_access: open_access,
        provider_ids: x.providers.get(&b.Id).cloned().map(LazyJson::from),
        remote_trailers: x.trailers.get(&b.Id).cloned().map(LazyJson::from),
        images: x.images.get(&b.Id).cloned().map(db::Json),
        created_at: created(b.DateCreated.as_deref()),
        refreshed_at: b.DateLastRefreshed.as_deref().and_then(instant),
        updated_at: now(),
    };
    Some(Item { id: b.Id, kind, values, media, value_rows })
}
