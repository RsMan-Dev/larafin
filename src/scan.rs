//! Scans the library folders of the `media` disk: new files become items, vanished files are removed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;
use std::str::FromStr;

use laravel::console::{Console, command};
use laravel::db;
use laravel::model::{create, joined, update};
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;
use serde::Serialize;
use serde_json::Value;

use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::edit::sync_genres;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::socket;
use crate::jellyfin::strings;
use crate::models::{Chapter, Image, Item, ItemPerson, Library, LibraryNotice, Media, MediaStream, Person, SeriesProgress, Trailer, media_file};

mod artwork;
pub mod books;
mod covers;
mod embedded;
mod exif;
pub mod extras;
pub mod music;
mod music_videos;
pub mod naming;
pub mod nfo;
mod opf;
pub mod photos;
pub mod sidecar;
use nfo::{Nfo, read_nfo};


#[derive(Debug, Default)]
pub struct Counts {
    pub added: u64,
    pub removed: u64,
    /// The items a scan created, rewrote or removed; `announce` tells the open clients of them.
    pub added_ids: Vec<Uuid>,
    pub updated_ids: Vec<Uuid>,
    pub removed_ids: Vec<Uuid>,
}

/// Jellyfin's `LibraryChanged` data: lists of item ids, PascalCase as the other models.
#[derive(Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct LibraryChanged {
    items_added: Vec<String>,
    items_updated: Vec<String>,
    items_removed: Vec<String>,
    folders_added_to: Vec<String>,
    folders_removed_from: Vec<String>,
    collection_folders: Vec<String>,
}

/// What the extensions' `library-scanned` event carries: every changed id.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct LibraryScanned<'a> {
    library: Uuid,
    added: &'a [Uuid],
    updated: &'a [Uuid],
    removed: &'a [Uuid],
}

/// Sends the changes to every open session; the web client reads only the first 12 added items.
fn announce(library: Uuid, counts: &Counts) {
    let ids = |list: &[Uuid]| list.iter().map(|id| id.simple().to_string()).collect::<Vec<_>>();
    let change = LibraryChanged {
        items_added: ids(&counts.added_ids[..counts.added_ids.len().min(12)]),
        items_updated: ids(&counts.updated_ids),
        items_removed: ids(&counts.removed_ids),
        // Jellyfin names the folders that changed, so a client reloads that library's views.
        folders_added_to: if counts.added_ids.is_empty() { vec![] } else { ids(&[library]) },
        folders_removed_from: if counts.removed_ids.is_empty() { vec![] } else { ids(&[library]) },
        ..Default::default()
    };
    if change.items_added.is_empty() && change.items_updated.is_empty() && change.items_removed.is_empty() {
        return;
    }
    socket::send_all("LibraryChanged", change);
}

/// Adds the video files of a library that have no item yet, then removes the items whose files are gone.
pub async fn scan(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
    let counts = scan_library(library, ffprobe).await?;
    // A queue worker scans without the sessions' sockets: the server relays the change.
    if !(counts.added_ids.is_empty() && counts.updated_ids.is_empty() && counts.removed_ids.is_empty()) {
        create!(LibraryNotice { library_id: library.id, added: db::Json(counts.added_ids.clone()), updated: db::Json(counts.updated_ids.clone()), removed: db::Json(counts.removed_ids.clone()) }).await?;
    }
    Ok(counts)
}

/// Tells the open sessions and the extensions what the scans changed, then forgets it; ticks on the server only.
pub async fn relay() -> laravel::Result<()> {
    for notice in LibraryNotice::query().order_by(LibraryNotice::id).get().await? {
        let counts = Counts { added_ids: notice.added.0.clone(), updated_ids: notice.updated.0.clone(), removed_ids: notice.removed.0.clone(), ..Default::default() };
        announce(notice.library_id, &counts);
        let changed = LibraryScanned { library: notice.library_id, added: &counts.added_ids, updated: &counts.updated_ids, removed: &counts.removed_ids };
        crate::extensions::calls::dispatch(crate::extensions::EventKind::LibraryScanned, None, None, changed);
        LibraryNotice::query().filter(LibraryNotice::id.eq(notice.id)).delete().await?;
    }
    Ok(())
}

async fn scan_library(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    if !matches!(library.kind.as_str(), "movies" | "tvshows" | "music" | "photos" | "books" | "musicvideos" | "mixed") {
        return Ok(counts);
    }
    let disk = storage::disk("media")?;
    let mut found: Vec<(&str, String)> = Vec::new();
    for root in library.paths.iter() {
        let root = root.trim_matches('/');
        let files: Vec<String> = disk.all_files(root).try_collect().await?;
        // Every file counts as present; only videos that are not extras become items.
        found.extend(files.into_iter().map(|f| (root, f)));
    }
    if library.kind == "music" {
        let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
        return music::scan_music(library, ffprobe, &found, &mut items).await;
    }
    if matches!(library.kind.as_str(), "photos" | "books") {
        let mut items = Item::query().filter(Item::library_id.eq(library.id)).get().await?;
        return match library.kind.as_str() {
            "photos" => photos::scan_photos(library, ffprobe, &found, &mut items).await,
            _ => books::scan_books(library, ffprobe, &found, &items).await,
        };
    }

    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
    let tv = library.kind == "tvshows";
    // A show file must sit in a series folder, not at the library root.
    let videos: Vec<(&str, &str)> = found.iter().filter(|(r, f)| is_video(f) && !is_extra(r, f) && extras::extra_rule(r, f).is_none() && (!tv || below(r, f).contains('/'))).map(|(r, f)| (*r, f.as_str())).collect();
    add_items(library, ffprobe, &listed, &videos, &mut items, &mut counts).await?;
    refresh_images(&listed, &found, &mut items).await?;
    let kept = if tv { folder_seasons(library, &found, &videos, &mut items).await? } else { HashSet::new() };

    // An unmounted share lists nothing: only roots that listed a file may lose items.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let under_live = |p: &str| live.iter().any(|root| p.starts_with(&format!("{root}/")));
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode" | "MusicVideo" | "Video") && i.path.as_deref().is_some_and(|p| under_live(p)) && stored_files(i).iter().all(|f| !listed.contains(f)))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        // The versions of a removed primary are handed to the first one left, by name; the others point at it.
        let mut heads: HashMap<Uuid, Uuid> = HashMap::new();
        let mut rest = Item::query().filter(Item::primary_version_id.is_in(&gone)).order_by(Item::name).get().await?;
        rest.retain(|v| !gone.contains(&v.id));
        for v in rest {
            let Some(old) = v.primary_version_id else { continue };
            let head = *heads.entry(old).or_insert(v.id);
            Item::query().filter(Item::id.eq(v.id)).update().primary_version_id((head != v.id).then_some(head)).await?;
        }
        counts.removed_ids = gone.clone();
        counts.removed = destroy(items.iter().filter(|i| gone.contains(&i.id)).collect()).await?;
    }
    // Every scan: a season folder that lost its extras goes too.
    if tv && prune(library, "Season", &kept).await? + counts.removed > 0 {
        prune(library, "Series", &kept).await?;
    }
    extras::scan_extras(library, ffprobe, &found).await?;
    if tv {
        crate::jellyfin::episode_order::rebuild(Item::library_id.eq(library.id)).await?;
    }
    SeriesProgress::rebuild().await?;
    refresh_statistics().await?;
    Ok(counts)
}

/// Fresh planner statistics; without them SQLite reads every episode to find one series'. Postgres keeps its own through autovacuum.
pub async fn refresh_statistics() -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if connection.driver() == db::Driver::Sqlite {
        db::query!(connection, "ANALYZE").statement().await?;
    }
    Ok(())
}

/// Adds the movies or episodes of a library. A group (stacked parts, or versions of one movie or episode) shares one
/// item: a file that joins a known group joins its item, and a stack whose parts changed is rewritten.
async fn add_items(library: &Library, ffprobe: &str, listed: &HashSet<&str>, videos: &[(&str, &str)], items: &mut Vec<Item>, counts: &mut Counts) -> laravel::Result<()> {
    let tv = library.kind == "tvshows";
    let owners: HashMap<String, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.kind.as_str(), "Movie" | "Episode" | "MusicVideo" | "Video"))
        .flat_map(|(n, i)| stored_files(i).into_iter().map(move |f| (f.to_owned(), n)))
        .collect();
    let mut groups: BTreeMap<(u8, String), Vec<(i32, &str, &str)>> = BTreeMap::new();
    for &(root, file) in videos {
        let (key, rank) = group_key(root, file, tv);
        groups.entry(key).or_default().push((rank, root, file));
    }
    for ((kind, _), mut members) in groups {
        members.sort();
        let root = members[0].1;
        let files: Vec<&str> = members.iter().map(|m| m.2).collect();
        let known = members.iter().find_map(|m| owners.get(m.2).copied());
        if kind == 1 {
            match known {
                Some(n) if stored_files(&items[n]) != files => {
                    refresh_stack(ffprobe, items[n].id, &files).await?;
                    counts.updated_ids.push(items[n].id);
                }
                Some(_) => {}
                None => {
                    let id = create_item(library, ffprobe, listed, items, root, &files, None, None).await?;
                    counts.added += 1;
                    counts.added_ids.push(id);
                }
            }
            continue;
        }
        let mut primary = known.map(|n| items[n].primary_version_id.unwrap_or(items[n].id));
        let names = if tv && members.len() > 1 { version_names(&members).into_iter().map(Some).collect() } else { vec![None; members.len()] };
        for (i, m) in members.iter().enumerate().filter(|(_, m)| !owners.contains_key(m.2)) {
            let id = create_item(library, ffprobe, listed, items, m.1, &[m.2], primary, names[i].clone()).await?;
            primary = primary.or(Some(id));
            counts.added += 1;
            counts.added_ids.push(id);
        }
    }
    Ok(())
}

/// Rereads the local pictures of the movies, episodes and series kept, as Jellyfin's scan does: a picture added
/// beside a known item shows, one removed goes; uploaded and downloaded ones stay.
async fn refresh_images(listed: &HashSet<&str>, found: &[(&str, String)], items: &mut [Item]) -> laravel::Result<()> {
    let roots: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    // A season has no path: its series folder, and the folder of its episodes when it is not the series' own.
    let seasons: HashMap<Uuid, (String, Option<String>)> = items.iter().filter(|i| i.kind == "Season").filter_map(|season| {
        let series = items.iter().find(|i| Some(i.id) == season.parent_id)?.path.clone()?;
        // An unmounted share lists no picture: its seasons keep theirs.
        roots.iter().any(|r| series.starts_with(&format!("{r}/"))).then_some(())?;
        let dir = items.iter().filter(|e| e.kind == "Episode" && e.parent_id == Some(season.id)).find_map(|e| e.path.as_deref()?.rsplit_once('/').map(|(d, _)| d.to_owned()));
        Some((season.id, (series.clone(), dir.filter(|d| *d != series))))
    }).collect();
    for item in items.iter_mut() {
        if let (Some((series, dir)), Some(number)) = (seasons.get(&item.id), item.index_number) {
            let images = artwork::merge(artwork::season_images(listed, series, dir.as_deref(), number), item.images.as_ref().map(|j| j.0.as_slice()));
            if images.as_ref() != item.images.as_ref().map(|j| &j.0) {
                update!(item { images: images.map(db::Json) }).await?;
            }
            continue;
        }
        let Some(path) = item.path.clone() else { continue };
        let Some(root) = roots.iter().find(|r| path.starts_with(&format!("{r}/"))) else { continue };
        let (dir, last) = path.rsplit_once('/').unwrap_or(("", &path));
        let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
        let pictures = match item.kind.as_str() {
            "Series" => artwork::folder_images(listed, &path, false),
            "Episode" => artwork::file_images(listed, dir, stem),
            "Movie" | "MusicVideo" | "Video" => {
                let folder = if dir != *root { artwork::folder_images(listed, dir, true) } else { Vec::new() };
                artwork::complete(folder, artwork::file_images(listed, dir, part_of(stem).map_or(stem, |(base, _)| base)))
            }
            _ => continue,
        };
        let images = artwork::merge(pictures, item.images.as_ref().map(|j| j.0.as_slice()));
        if images.as_ref() != item.images.as_ref().map(|j| &j.0) {
            update!(item { images: images.map(db::Json) }).await?;
        }
    }
    Ok(())
}

/// Rewrites a stack's item for the parts now on disk: the first is its file, the others its `additional_parts`.
pub async fn refresh_stack(ffprobe: &str, id: Uuid, files: &[&str]) -> laravel::Result<()> {
    let mut item = Item::query().filter(Item::id.eq(id)).first_or_fail().await?;
    let Some(library_id) = item.library_id else { return Ok(()) };
    let library = Library::query().filter(Library::id.eq(library_id)).first_or_fail().await?;
    let (media, runtime, size, _) = media_of(ffprobe, &library, files).await?;
    update!(item { path: Some(files[0].to_owned()), runtime_seconds: runtime, size: Some(size) }).await?;
    item.save_media(media).await?;
    Ok(())
}

/// Adds a recording being written as an item of its recordings library: with `series_root` (the folder holding its
/// series folder) an episode under its series and season, else a movie named after its folder.
pub async fn add_recording(library: &Library, ffprobe: &str, file: &str, series_root: Option<&str>, nfos: &[String]) -> laravel::Result<Uuid> {
    let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
    let mut shaped = library.clone();
    shaped.kind = if series_root.is_some() { "tvshows" } else { "movies" }.to_owned();
    let listed = nfos.iter().map(String::as_str).collect();
    let id = create_item(&shaped, ffprobe, &listed, &mut items, series_root.unwrap_or(""), &[file], None, None).await?;
    if series_root.is_some() {
        crate::jellyfin::episode_order::rebuild(Item::id.eq(id)).await?;
    }
    announce(library.id, &Counts { added_ids: vec![id], ..Default::default() });
    Ok(id)
}

/// The season `number` of a series, created when missing.
async fn season_of(library: &Library, items: &mut Vec<Item>, series: Uuid, number: i32, images: Vec<Image>) -> laravel::Result<Uuid> {
    if let Some(season) = items.iter().find(|i| i.kind == "Season" && i.parent_id == Some(series) && i.index_number == Some(number)) {
        return Ok(season.id);
    }
    // Jellyfin's SeasonResolver: the server's "Season {0}", and the library's season zero name (default "Specials").
    let zero = library.options.as_ref().and_then(|o| o["SeasonZeroDisplayName"].as_str()).filter(|n| !n.trim().is_empty());
    let name = if number == 0 { zero.unwrap_or("Specials").to_owned() } else { strings::server("NameSeasonNumber", &[&number.to_string()]).await? };
    let season = create!(Item { library_id: library.id, kind: "Season", parent_id: series, series_id: series, sort_name: Item::sort_key_of("Season", &name, None, Some(number)), name: name, index_number: number, images: artwork::merge(images, None).map(db::Json) }).await?;
    let id = season.id;
    items.push(season);
    Ok(id)
}

/// The season folders of known series that hold no episode (only extras, say): Jellyfin's SeasonResolver makes a
/// season of a season folder whatever it holds, while an extras folder is no season (CoreResolutionIgnoreRule).
async fn folder_seasons(library: &Library, found: &[(&str, String)], videos: &[(&str, &str)], items: &mut Vec<Item>) -> laravel::Result<HashSet<Uuid>> {
    let folder = |root: &str, file: &str| {
        let parts: Vec<&str> = below(root, file).split('/').collect();
        (parts.len() > 2).then(|| (format!("{root}/{}", parts[0]), parts[1].to_owned()))
    };
    let with_episodes: HashSet<(String, String)> = videos.iter().filter_map(|(r, f)| folder(r, f)).collect();
    let mut folders: BTreeSet<(String, i32)> = BTreeSet::new();
    for (series_path, name) in found.iter().filter_map(|(r, f)| folder(r, f)) {
        let extras = naming::EXTRA_RULES.iter().any(|r| r.kind == naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(&name));
        if extras || with_episodes.contains(&(series_path.clone(), name.clone())) {
            continue;
        }
        if let Some(number) = naming::tv::parse_season_path(&format!("{series_path}/{name}"), Some(&series_path), true, true).season {
            folders.insert((series_path, number));
        }
    }
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let mut kept = HashSet::new();
    for (series_path, number) in folders {
        // shortcut: a series is made from its episodes, so a series holding only extras has no season either.
        if let Some(series) = items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
            let images = artwork::season_images(&listed, &series_path, None, number);
            kept.insert(season_of(library, items, series, number, images).await?);
        }
    }
    // An unmounted share lists nothing: the seasons of its series stay.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let dead = |series: Option<Uuid>| !items.iter().any(|i| Some(i.id) == series && i.path.as_deref().is_some_and(|p| live.iter().any(|r| p.starts_with(&format!("{r}/")))));
    kept.extend(items.iter().filter(|i| i.kind == "Season" && dead(i.parent_id)).map(|i| i.id));
    Ok(kept)
}

/// Creates the item of `files[0]` (with `files[1..]` as its stacked parts) and writes its NFO. A show gets its
/// series and season first, created when missing.
async fn create_item(library: &Library, ffprobe: &str, listed: &HashSet<&str>, items: &mut Vec<Item>, root: &str, files: &[&str], version: Option<Uuid>, name: Option<String>) -> laravel::Result<Uuid> {
    let file = files[0];
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let base = part_of(stem).map_or(stem, |(base, _)| base);
    let (media, runtime, size, title) = media_of(ffprobe, library, files).await?;
    if library.kind == "tvshows" {
        let parts: Vec<&str> = below(root, file).split('/').collect();
        let series_path = format!("{root}/{}", parts[0]);
        let series = match items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
            Some(id) => id,
            None => {
                let (name, year) = naming::tv::resolve_series(&series_path);
                let images = artwork::merge(artwork::folder_images(listed, &series_path, false), None).map(db::Json);
                let series = create!(Item { library_id: library.id, kind: "Series", sort_name: Item::sort_key(&name), name: name, year: year, path: series_path.clone(), images: images }).await?;
                let series = apply_nfo(series, read_nfo_in(listed, &[format!("{series_path}/tvshow.nfo")])).await?;
                let id = series.id;
                items.push(series);
                id
            }
        };
        let numbers = episode_of(file);
        let folder = (parts.len() > 2).then(|| naming::tv::parse_season_path(dir, Some(&series_path), true, true).season).flatten();
        let number = numbers.and_then(|(season, _)| season).or(folder).unwrap_or(1);
        let images = artwork::season_images(listed, &series_path, (parts.len() > 2).then_some(dir), number);
        let season = season_of(library, items, series, number, images).await?;
        let name = name.or(title).unwrap_or_else(|| base.to_owned());
        let index = numbers.map(|(_, e)| e);
        let nfo_path = format!("{}.nfo", file.rsplit_once('.').map_or(file, |(stem, _)| stem));
        let created = modified_at(file).await;
        let mut episode = create!(Item { library_id: library.id, kind: "Episode", parent_id: season, series_id: series, parent_index_number: number, index_number: index, sort_name: Item::sort_key_of("Episode", &name, Some(number), index), name: name, path: file.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: artwork::merge(artwork::file_images(listed, dir, stem), None).map(db::Json), created_at: created }).await?;
        episode.save_media(media).await?;
        return Ok(apply_nfo(episode, read_nfo_in(listed, &[nfo_path])).await?.id);
    }
    let nfo = read_nfo_in(listed, &[format!("{dir}/movie.nfo"), format!("{dir}/{base}.nfo")]);
    // Jellyfin's MovieResolver names a movie in its own folder by the folder as it is, year included; the year still parses.
    let (name, year) = music_videos::name(library, root, dir, base, listed).map(|name| (name, None)).unwrap_or_else(|| match dir.rsplit('/').next().filter(|_| dir != root) {
        Some(folder) => (folder.to_owned(), title_and_year(folder).1),
        None => title_and_year(base),
    });
    let name = title.unwrap_or(name);
    // A movie in its own folder takes the folder's pictures first; its file's ones fill the kinds left.
    let folder = if dir != root { artwork::folder_images(listed, dir, true) } else { Vec::new() };
    let images = artwork::merge(artwork::complete(folder, artwork::file_images(listed, dir, base)), None).map(db::Json);
    let created = modified_at(file).await;
    let mut item = create!(Item { library_id: library.id, kind: music_videos::kind(library, dir == root), sort_name: Item::sort_key(&name), name: name, year: year, path: file.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: images, created_at: created }).await?;
    item.save_media(media).await?;
    Ok(music_videos::enrich(apply_nfo(item, nfo).await?, ffprobe, library.options.as_ref().unwrap_or(&Value::Null), &format!("{dir}/{base}.nfo")).await?.id)
}

/// The modification time of a file on the `media` disk, which its item is created at; now when the disk cannot tell.
async fn modified_at(file: &str) -> laravel::time::Timestamp {
    let modified = match storage::disk("media") {
        Ok(disk) => disk.last_modified(file).await.ok().flatten(),
        Err(_) => None,
    };
    modified.and_then(|t| laravel::time::Timestamp::try_from(t).ok()).unwrap_or_else(|| laravel::now().timestamp())
}

/// The `media` of a stack (its first file, the others as `additional_parts`), its runtime, its total size and the title
/// its first file carries, when the library reads those.
async fn media_of(ffprobe: &str, library: &Library, files: &[&str]) -> laravel::Result<(Media, Option<i32>, i64, Option<String>)> {
    let disk = storage::disk("media")?;
    let options = library.options.as_ref().unwrap_or(&Value::Null);
    let (mut media, mut runtime, mut size, mut title) = (Media::default(), None::<i32>, 0i64, None);
    for (n, part) in files.iter().enumerate() {
        size += disk.size(part).await? as i64;
        let info = probe(ffprobe, &media_file(part)?, true).await.unwrap_or(Value::Null);
        let (m, r) = if n == 0 { read_media(ffprobe, part, &info).await } else { media_from_probe(&info, &extension(part)) };
        if n == 0 {
            media = m;
            title = embedded::title(options, &info);
        }
        runtime = runtime.zip(r).map(|(a, b)| a + b).or(runtime.or(r));
    }
    embedded::filter_subtitles(options, &mut media);
    if files.len() > 1 {
        media.duration_ticks = None;
    }
    media.additional_parts = files[1..].iter().map(|f| f.to_string()).collect();
    Ok((media, runtime, size, title))
}

/// One file read by ffprobe: its `media`, sidecar subtitles first, and its runtime. An unreadable file is an error.
pub(crate) async fn media_of_file(ffprobe: &str, options: &Value, path: &str) -> laravel::Result<(Media, Option<i32>)> {
    let info = probe(ffprobe, &media_file(path)?, true).await?;
    let (mut media, runtime) = read_media(ffprobe, path, &info).await;
    embedded::filter_subtitles(options, &mut media);
    Ok((media, runtime))
}

async fn read_media(ffprobe: &str, path: &str, info: &Value) -> (Media, Option<i32>) {
    let (mut media, runtime) = media_from_probe(info, &extension(path));
    sidecar::prepend(&mut media, sidecar::external_subtitles(ffprobe, path).await);
    (media, runtime)
}

fn extension(path: &str) -> String {
    path.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase())
}

/// Writes what a NFO says over an item, with its genres, studios and cast. Without a NFO the item is returned as it is.
async fn apply_nfo(mut item: Item, nfo: Option<Nfo>) -> laravel::Result<Item> {
    if item.lock_data {
        return Ok(item);
    }
    let Some(nfo) = nfo else { return Ok(item) };
    let name = nfo.title.clone().unwrap_or_else(|| item.name.clone());
    let sort_name = match &nfo.sort_title {
        Some(forced) => Item::sort_key(forced),
        None => Item::sort_key_of(&item.kind, &name, item.parent_index_number, item.index_number),
    };
    let year = nfo.year.or(item.year);
    let premiere = nfo.premiere.or(item.premiere_date);
    let runtime = nfo.runtime_minutes.map(|m| m * 60).or(item.runtime_seconds);
    let studios = (!nfo.studios.is_empty()).then(|| db::Json(nfo.studios.clone()));
    let provider_ids = (!nfo.provider_ids.is_empty()).then(|| db::Json(nfo.provider_ids.iter().cloned().collect::<BTreeMap<_, _>>()));
    let trailers = item.remote_trailers.take().or_else(|| nfo.trailer.map(|url| db::Json(vec![Trailer { url, name: Some("Trailer".to_owned()), language: None }])));
    update!(item { name: name, sort_name: sort_name, year: year, premiere_date: premiere, runtime_seconds: runtime, original_title: nfo.original_title, original_language: nfo.original_language, overview: nfo.overview, tagline: nfo.tagline, community_rating: nfo.rating, official_rating: nfo.official_rating, studios: studios, provider_ids: provider_ids, remote_trailers: trailers, airs_before_season: nfo.airs_before_season, airs_after_season: nfo.airs_after_season, airs_before_episode: nfo.airs_before_episode }).await?;
    sync_genres(&item, &nfo.genres).await?;
    attach_cast(&item, &nfo.actors).await?;
    Ok(item)
}

/// Links the actors of a NFO in their order.
async fn attach_cast(item: &Item, actors: &[(String, Option<String>)]) -> laravel::Result<()> {
    let people: Vec<_> = actors.iter().map(|(name, role)| (name.clone(), "Actor", role.clone())).collect();
    attach_people(item, &people).await
}

/// Links people of any kind in their order, as (name, kind, role), creating the people not yet known: four queries for
/// the whole list, where a lookup, a create and an attach per person made sixty for a film of twenty.
pub(crate) async fn attach_people(item: &Item, actors: &[(String, &'static str, Option<String>)]) -> laravel::Result<()> {
    if actors.is_empty() {
        return Ok(());
    }
    // A person's id ignores case: "John Doe" and "JOHN DOE" are one person, kept under the first spelling met.
    let mut names: HashMap<Uuid, &str> = HashMap::new();
    for (name, _, _) in actors.iter().rev() {
        names.insert(name_id("Person", name), name);
    }
    let ids: Vec<Uuid> = names.keys().copied().collect();
    let known: Vec<Uuid> = Person::query().filter(Person::id.is_in(ids.clone())).pluck(Person::id).await?;
    let missing: Vec<Uuid> = ids.iter().copied().filter(|id| !known.contains(id)).collect();
    if !missing.is_empty() {
        db::table("people").insert_or_ignore(missing.iter().map(|id| { let name = names[id]; db::values! { id: *id, name: name, sort_name: name.to_ascii_lowercase(), search_name: crate::models::Item::search_key(name) } }).collect::<Vec<_>>()).await?;
        // A bulk insert fires no model event: an external search engine learns of the new people here.
        laravel::search::sync(Person::query().filter(Person::id.is_in(missing))).await?;
    }
    let people: HashMap<Uuid, Person> = Person::query().filter(Person::id.is_in(ids)).get().await?.into_iter().map(|p| (p.id, p)).collect();
    let cast: Vec<_> = actors
        .iter()
        .enumerate()
        .filter_map(|(i, (name, kind, role))| Some((people.get(&name_id("Person", name))?, joined!(ItemPerson { kind: kind.to_string(), role: role.clone(), position: i as i32 }))))
        .collect();
    item.people().attach(cast).await
}

/// The first of `names` that the disk lists, read as a NFO file.
fn read_nfo_in(listed: &HashSet<&str>, names: &[String]) -> Option<Nfo> {
    let name = names.iter().find(|n| listed.contains(n.as_str()))?;
    read_nfo(&media_file(name).ok()?)
}

/// The group of a video file and its rank in the group: stacked parts (kind 1, by part number), versions in one
/// folder (kind 2, the plain name first), or the file alone (kind 0). In a show, versions are the files of one episode.
fn group_key(root: &str, file: &str, tv: bool) -> ((u8, String), i32) {
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    if let Some((base, part)) = part_of(stem) {
        return ((1, format!("{dir}/{base}").to_lowercase()), part);
    }
    if tv {
        let words = episode(stem).map_or(0, |(_, _, rest)| rest.split([' ', '-', '.', '_']).filter(|w| !w.is_empty()).count() as i32);
        return match episode_of(file) {
            Some((season, number)) => ((2, format!("{dir}/S{}E{number}", season.unwrap_or(-1))), words),
            None => ((0, file.to_owned()), 0),
        };
    }
    let folder = dir.rsplit('/').next().unwrap_or_default();
    if dir != root {
        if let Some(label) = version_label(stem, folder) {
            // As Jellyfin's VideoListResolver: the plain name, then resolutions ("1080p") highest first, then the rest.
            let height = label.strip_suffix(['p', 'i', 'P', 'I']).and_then(|h| h.parse::<i32>().ok()).filter(|h| (1..10_000).contains(h));
            let rank = if label.is_empty() { 0 } else { height.map_or(20_000, |h| 10_000 - h) };
            return ((2, dir.to_owned()), rank);
        }
    }
    ((0, file.to_owned()), 0)
}

/// The names of the versions of one episode, primary first. The words all of them share name the episode, else
/// "Episode {e}"; another version is named by its words after those, or by the episode name when it has none.
fn version_names(members: &[(i32, &str, &str)]) -> Vec<String> {
    let parsed: Vec<Option<(i32, i32, &str)>> = members.iter().map(|m| episode(stem_of(m.2))).collect();
    let number = episode_of(members[0].2).map_or(0, |(_, e)| e);
    let words: Vec<Vec<&str>> = parsed.iter().map(|p| p.map_or(Vec::new(), |(_, _, rest)| rest.split([' ', '-', '.', '_']).filter(|w| !w.is_empty()).collect())).collect();
    let mut shared = words[0].clone();
    for w in &words[1..] {
        let n = shared.iter().zip(w).take_while(|(a, b)| a == b).count();
        shared.truncate(n);
    }
    let episode = if shared.is_empty() { format!("Episode {number}") } else { shared.join(" ") };
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let rest = if i == 0 { String::new() } else { w[shared.len()..].join(" ") };
            if rest.is_empty() { episode.clone() } else { rest }
        })
        .collect()
}

/// The file name of a path without its folder and extension.
fn stem_of(file: &str) -> &str {
    let last = file.rsplit('/').next().unwrap_or(file);
    last.rsplit_once('.').map_or(last, |(stem, _)| stem)
}

/// A video path below its library root.
fn below<'a>(root: &str, file: &'a str) -> &'a str {
    file.strip_prefix(root).unwrap_or(file).trim_start_matches('/')
}

/// The files of a movie or episode item: its own file, then its stacked parts.
fn stored_files(item: &Item) -> Vec<&str> {
    item.path.as_deref().into_iter().chain(item.media_data().into_iter().flat_map(|m| m.additional_parts.iter().map(String::as_str))).collect()
}

/// The base name and part number of a stacked file, by Jellyfin's stacking rules: "Film cd1", "Film.Part.2" and
/// "Film (2020)[dvd b]" give ("Film", 1), ("Film", 2) and ("Film (2020)", 2).
fn part_of(stem: &str) -> Option<(&str, i32)> {
    naming::VIDEO_FILE_STACKING_RULES.iter().find_map(|rule| {
        let caps = rule.regex.captures(stem).ok()??;
        let (base, number) = (caps.name("filename")?, caps.name("number")?.as_str());
        let number = if rule.numerical { number.parse().ok()? } else { i32::from(number.to_ascii_lowercase().as_bytes()[0] - b'a') + 1 };
        (!base.as_str().is_empty()).then_some((&stem[..base.end()], number))
    })
}

/// The label of a file named after its folder: "" for the plain name, "1080p" for "Film - 1080p" or "Film-1080p".
fn version_label<'a>(stem: &'a str, folder: &str) -> Option<&'a str> {
    if !stem.get(..folder.len())?.eq_ignore_ascii_case(folder) {
        return None;
    }
    let rest = &stem[folder.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let label = rest.strip_prefix(" - ").or_else(|| rest.strip_prefix('-'))?.trim();
    (!label.is_empty()).then_some(label)
}

/// Deletes the items of `kind` in the library that have no child left.
async fn prune(library: &Library, kind: &str, kept: &HashSet<Uuid>) -> laravel::Result<u64> {
    let items = Item::query().filter(Item::library_id.eq(library.id)).get().await?;
    let parents: HashSet<Uuid> = items.iter().filter_map(|i| i.parent_id).collect();
    let empty: Vec<Uuid> = items.iter().filter(|i| i.kind == kind && !parents.contains(&i.id) && !kept.contains(&i.id)).map(|i| i.id).collect();
    if empty.is_empty() {
        return Ok(0);
    }
    destroy(items.iter().filter(|i| empty.contains(&i.id)).collect()).await
}

/// Deletes items, and the files of the pictures uploaded or downloaded for them, which nothing else would remove.
pub(crate) async fn destroy(items: Vec<&Item>) -> laravel::Result<u64> {
    let images: Vec<Image> = items.iter().flat_map(|i| i.images.as_ref().map_or(&[][..], |j| j.0.as_slice())).cloned().collect();
    let removed = Item::destroy(items.iter().map(|i| i.id).collect::<Vec<_>>()).await?;
    for image in &images {
        crate::jellyfin::api::images::forget(image).await?;
    }
    Ok(removed)
}

#[command("library:scan")]
async fn scan_libraries(console: &mut Console) -> laravel::Result<u8> {
    let ffprobe = laravel::config().section::<Transcoding>().ffprobe.clone();
    for library in Library::query().order_by(Library::name).get().await? {
        let counts = scan(&library, &ffprobe).await?;
        // The id lists would flood the console: the counts only.
        console.line(format!("{}: added {}, removed {}", library.name, counts.added, counts.removed));
    }
    Ok(0)
}

/// The ffprobe JSON of a file: format, streams and chapters, and for a video the first frame when the prober can
/// stop there (jellyfin-ffmpeg's `-only_first_vframe`), as Jellyfin reads HDR10+ from it.
pub async fn probe(ffprobe: &str, file: &Path, video: bool) -> laravel::Result<Value> {
    static FIRST_VFRAME: tokio::sync::OnceCell<bool> = tokio::sync::OnceCell::const_new();
    let mut flags = vec!["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"];
    let check = || async {
        let args = [ffprobe, "-loglevel", "quiet", "-f", "lavfi", "-i", "nullsrc=s=1x1:d=1", "-only_first_vframe"];
        Process::new(args.map(OsStr::new).to_vec()).timeout(30.seconds()).run().await.is_ok_and(|r| r.successful())
    };
    if video && *FIRST_VFRAME.get_or_init(check).await {
        flags.extend(["-show_frames", "-only_first_vframe"]);
    } else if video {
        // A stock ffprobe opens the decoder, and so reports `refs` (RefFrames), only once frames are requested.
        flags.extend(["-show_frames", "-read_intervals", "%+#1"]);
    }
    let args: Vec<&OsStr> = std::iter::once(ffprobe).chain(flags).map(OsStr::new).chain([file.as_os_str()]).collect();
    let result = Process::new(args).timeout(2.minutes()).run().await?.ensure_successful()?;
    Ok(serde_json::from_slice(result.output_bytes())?)
}

/// The `media` of a file (container, streams, chapters) and its runtime in seconds.
pub fn media_from_probe(probe: &Value, container: &str) -> (Media, Option<i32>) {
    let mut streams: Vec<MediaStream> = probe["streams"].as_array().into_iter().flatten().map(stream).collect();
    for frame in probe["frames"].as_array().into_iter().flatten() {
        if side_data(&frame["side_data_list"], "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)").is_some() {
            let index = frame["stream_index"].as_i64();
            streams.iter_mut().filter(|s| s.index == index).for_each(|s| s.hdr10_plus_present_flag = Some(true));
        }
    }
    let chapters = probe["chapters"].as_array().into_iter().flatten()
        .map(|c| Chapter { start_seconds: text::<f64>(&c["start_time"]).unwrap_or_default(), name: string(&c["tags"]["title"]), ..Default::default() })
        .collect();
    let duration = text::<f64>(&probe["format"]["duration"]);
    let runtime = duration.map(|d| d.round() as i32);
    let format = normalize_format(probe["format"]["format_name"].as_str().unwrap_or_default(), &streams);
    let mut media = Media { container: Some(container.to_owned()), format, streams, chapters, duration_ticks: duration.map(|d| (d * 1e7).round() as i64), ..Default::default() };
    fill_bitrates(probe, &mut media);
    (media, runtime)
}

/// Jellyfin's `NormalizeFormat`: ffprobe's format name with mpegvideo, mpegts and matroska renamed, and webm kept
/// only when every track is one WebM holds.
fn normalize_format(format: &str, streams: &[MediaStream]) -> Option<String> {
    let webm = streams.iter().filter(|s| s.file_name.is_none()).all(|s| match (s.kind.as_str(), s.codec.as_deref().unwrap_or_default()) {
        ("Video", codec) => ["av1", "vp8", "vp9"].contains(&codec),
        ("Audio", codec) => ["opus", "vorbis"].contains(&codec),
        _ => false,
    });
    let names: Vec<&str> = format.split(',').filter_map(|name| match name.to_ascii_lowercase().as_str() {
        "mpegvideo" => Some("mpeg"),
        "mpegts" => Some("ts"),
        "matroska" => Some("mkv"),
        "webm" => webm.then_some("webm"),
        _ => Some(name),
    }).collect();
    Some(names.join(",")).filter(|n| !n.is_empty())
}

/// Jellyfin's `ProbeResultNormalizer`: missing track bitrates estimated, then the container's, else the tracks' sum.
fn fill_bitrates(probe: &Value, media: &mut Media) {
    let format = text::<i32>(&probe["format"]["bit_rate"]).map(i64::from);
    let audio_file = !probe["streams"].as_array().into_iter().flatten().any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let streams = &mut media.streams;
    for s in streams.iter_mut().filter(|s| s.kind == "Audio" && s.bit_rate.is_none()) {
        s.bit_rate = if audio_file { format } else { estimated_audio_bitrate(s) };
    }
    let videos: Vec<usize> = (0..streams.len()).filter(|&i| streams[i].kind == "Video").collect();
    if let (Some(total), false, [video]) = (format, audio_file, videos.as_slice()) {
        let others = || streams.iter().filter(|s| s.kind != "Video" && !s.is_external);
        if streams[*video].bit_rate.is_none() && others().filter(|s| s.kind == "Audio").all(|s| s.bit_rate.is_some()) {
            let rest = total - others().filter_map(|s| s.bit_rate).sum::<i64>();
            streams[*video].bit_rate = (rest > 0).then_some(rest);
        }
    }
    media.bitrate = format.or_else(|| Some(streams.iter().filter(|s| !s.is_external).filter_map(|s| s.bit_rate).sum()).filter(|&b| b > 0));
}

/// Jellyfin's `GetEstimatedAudioBitrate`: a typical bitrate for an audio track ffprobe gave none for.
fn estimated_audio_bitrate(s: &MediaStream) -> Option<i64> {
    let channels = s.channels.filter(|&c| c >= 1)?;
    let multi = channels > 2;
    let pick = |many: i64, few: i64| Some(if multi { many } else { few });
    match s.codec.as_deref()?.to_lowercase().as_str() {
        "aac" | "mp3" | "mp2" => pick(320_000, 192_000),
        "ac3" | "eac3" => pick(640_000, 192_000),
        "dts" | "dca" if s.profile.as_deref().is_some_and(|p| p.to_lowercase().contains("hd ma")) => Some(channels * 700_000),
        "dts" | "dca" => pick(1_509_000, 768_000),
        "opus" => pick(256_000, 128_000),
        "vorbis" => pick(320_000, 160_000),
        "wmav1" | "wmav2" | "wmapro" => pick(384_000, 192_000),
        "flac" | "alac" => Some(channels * 480_000),
        "truehd" | "mlp" => Some(channels * 700_000),
        _ => None,
    }
}

/// A track's bitrate: ffprobe's, else for audio and video the Matroska `BPS` tag, else `NUMBER_OF_BYTES` over `DURATION`.
fn stream_bitrate(s: &Value) -> Option<i64> {
    let tag = |name: &str| s["tags"][format!("{name}-eng")].as_str().or(s["tags"][name].as_str()).map(str::to_owned);
    let from_tags = || {
        let bps = tag("BPS").and_then(|b| b.parse::<i64>().ok()).filter(|&b| b > 0);
        bps.or_else(|| {
            let seconds = tag("DURATION")?.split(':').try_fold(0.0, |acc, part| part.parse::<f64>().ok().map(|n| acc * 60.0 + n))?;
            let bytes = tag("NUMBER_OF_BYTES")?.parse::<i64>().ok()?;
            Some((bytes as f64 * 8.0 / seconds) as i64).filter(|&b| seconds >= 1.0 && b > 0)
        })
    };
    text::<i64>(&s["bit_rate"]).filter(|&b| b > 0).or_else(|| matches!(s["codec_type"].as_str(), Some("audio" | "video")).then(from_tags).flatten())
}

fn side_data<'a>(list: &'a Value, kind: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|d| d["side_data_type"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(kind)))
}

fn stream(s: &Value) -> MediaStream {
    let kind = match s["codec_type"].as_str() {
        Some("video") => "Video",
        Some("audio") => "Audio",
        Some("subtitle") => "Subtitle",
        Some("attachment") => "EmbeddedImage",
        _ => "Data",
    };
    let flag = |name: &str| s["disposition"][name] == 1;
    let record = side_data(&s["side_data_list"], "DOVI configuration record");
    let dovi = |name: &str| record.and_then(|d| d[name].as_i64());
    MediaStream {
        index: s["index"].as_i64(),
        kind: kind.to_owned(),
        codec: match s["codec_name"].as_str() {
            Some("hdmv_pgs_subtitle") => Some("PGSSUB".to_owned()),
            Some("dvd_subtitle") => Some("DVDSUB".to_owned()),
            codec => codec.map(str::to_owned),
        },
        language: string(&s["tags"]["language"]),
        title: string(&s["tags"]["title"]),
        file_name: string(&s["tags"]["filename"]),
        mime_type: string(&s["tags"]["mimetype"]),
        is_default: flag("default"),
        is_forced: flag("forced"),
        is_original: flag("original"),
        is_external: false,
        is_hearing_impaired: Some(flag("hearing_impaired")),
        uploaded: false,
        channels: s["channels"].as_i64(),
        channel_layout: string(&s["channel_layout"]),
        bit_rate: stream_bitrate(s),
        bit_depth: bit_depth(s, kind),
        sample_rate: text(&s["sample_rate"]),
        width: s["width"].as_i64(),
        height: s["height"].as_i64(),
        average_frame_rate: rate(&s["avg_frame_rate"]),
        real_frame_rate: rate(&s["r_frame_rate"]),
        profile: string(&s["profile"]),
        level: s["level"].as_f64(),
        pixel_format: string(&s["pix_fmt"]),
        color_primaries: string(&s["color_primaries"]),
        color_space: string(&s["color_space"]),
        color_transfer: string(&s["color_transfer"]),
        aspect_ratio: aspect_ratio(s).filter(|_| kind == "Video"),
        ref_frames: s["refs"].as_i64(),
        time_base: string(&s["time_base"]),
        is_interlaced: Some(s["field_order"].as_str().is_some_and(|f| f != "progressive")),
        codec_tag: string(&s["codec_tag_string"]).filter(|t| !t.contains("[0]")),
        dv_version_major: dovi("dv_version_major"),
        dv_version_minor: dovi("dv_version_minor"),
        dv_profile: dovi("dv_profile"),
        dv_level: dovi("dv_level"),
        rpu_present_flag: dovi("rpu_present_flag"),
        el_present_flag: dovi("el_present_flag"),
        bl_present_flag: dovi("bl_present_flag"),
        dv_bl_signal_compatibility_id: dovi("dv_bl_signal_compatibility_id"),
        hdr10_plus_present_flag: None,
        path: None,
    }
}

/// Bits per sample, else from the pixel format (yuv420p10le is 10 bits), as players expect it for video.
fn bit_depth(s: &Value, kind: &str) -> Option<i64> {
    let samples = text::<i64>(&s["bits_per_raw_sample"]).or_else(|| s["bits_per_sample"].as_i64()).filter(|b| *b > 0);
    let pixels = s["pix_fmt"].as_str().filter(|_| kind == "Video").map(|f| if f.contains("12") { 12 } else if f.contains("10") { 10 } else { 8 });
    samples.or(pixels)
}

/// The display ratio named as players show it ("16:9", "2.40:1"), else as ffprobe gives it.
fn aspect_ratio(s: &Value) -> Option<String> {
    let given = s["display_aspect_ratio"].as_str().filter(|r| !r.starts_with("0:"));
    let (w, h) = given.and_then(|r| r.split_once(':')).and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?)))
        .or_else(|| Some((s["width"].as_f64()?, s["height"].as_f64()?)))?;
    let ratio = w / h;
    let named = [(1.7778, 0.03, "16:9"), (1.3333, 0.05, "4:3"), (1.41, 0.01, "1.41:1"), (1.5, 0.01, "1.5:1"), (1.6, 0.01, "1.6:1"), (1.6667, 0.01, "5:3"), (1.85, 0.02, "1.85:1"), (2.35, 0.025, "2.35:1"), (2.4, 0.025, "2.40:1")];
    named.iter().find(|(r, delta, _)| (ratio - r).abs() <= *delta).map(|(_, _, name)| name.to_string()).or_else(|| given.map(str::to_owned))
}

/// A number written as text, as ffprobe writes most values.
fn text<T: FromStr>(v: &Value) -> Option<T> {
    v.as_str()?.parse().ok()
}

fn string(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// A frame rate written "num/den", None when the denominator is 0.
fn rate(v: &Value) -> Option<f64> {
    let (num, den) = v.as_str()?.split_once('/')?;
    let (num, den): (f64, f64) = (num.parse().ok()?, den.parse().ok()?);
    (den != 0.0).then(|| num / den)
}

/// Title and year of a movie name, as Jellyfin's `ParseName`: "Alien (1979)" and "Alien.1979.1080p" both give
/// ("Alien", Some(1979)).
pub fn title_and_year(name: &str) -> (String, Option<i32>) {
    let (title, year) = naming::video::clean_date_time(name);
    (naming::video::clean_string(&title).unwrap_or(title), year)
}

/// Season and episode numbers of a show file, by Jellyfin's episode expressions: "Show/Season 2/05 - Title.mkv"
/// gives (None, 5), the season then coming from the folder.
pub fn episode_of(file: &str) -> Option<(Option<i32>, i32)> {
    let found = naming::tv::resolve_episode(&format!("/{file}"), false, None, None, None, true)?;
    Some((found.season, found.episode?))
}

/// Season, episode and the text after a plain "S01E02" or "2x05" marker: the rest names the episode and its versions.
fn episode(stem: &str) -> Option<(i32, i32, &str)> {
    stem.char_indices().find_map(|(i, c)| {
        let (season, rest) = match c {
            's' | 'S' => digits(&stem[i + 1..])?,
            c if c.is_ascii_digit() && !stem[..i].ends_with(|p: char| p.is_ascii_digit()) => digits(&stem[i..])?,
            _ => return None,
        };
        let (episode, rest) = digits(rest.strip_prefix(['e', 'E', 'x', 'X'])?)?;
        Some((season, episode, rest))
    })
}

/// A leading run of digits, and the text after it.
fn digits(s: &str) -> Option<(i32, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    Some((s[..end].parse().ok()?, &s[end..]))
}

/// A video file Jellyfin lists, outside the DVD and Blu-ray folder structures that it plays as one disc.
fn is_video(file: &str) -> bool {
    // shortcut: disc folders are skipped, not played as one item; upgrade when larafin plays VIDEO_TS/BDMV.
    naming::video::is_video_file(file) && !file.split('/').any(|d| d.eq_ignore_ascii_case("video_ts") || d.eq_ignore_ascii_case("bdmv"))
}

/// Trailers, samples and bonus clips, by Jellyfin's extra rules, or anywhere below an extras folder.
fn is_extra(root: &str, file: &str) -> bool {
    let mut folders = below(root, file).rsplit('/').skip(1);
    naming::video::extra_info(file, root).is_some() || folders.any(|d| naming::EXTRA_RULES.iter().any(|r| r.kind == naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(d)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn extras_are_not_items() {
        assert!(is_extra("tv", "tv/Show/Season 1/Show S01E01-sample.mkv"));
        assert!(is_extra("movies", "movies/Alien (1979)/Trailers/teaser.mp4"));
        assert!(is_extra("movies", "movies/Alien (1979)/Extras/Making of/part.mkv"));
        assert!(is_extra("movies", "movies/Alien (1979)/Alien (1979).trailer.mkv"));
        assert!(!is_extra("tv", "tv/Show/Season 1/Show S01E01.mkv"));
        assert!(!is_extra("movies", "movies/Other (2020)/Other (2020).mkv"));
    }

    #[test]
    fn titles_and_years() {
        assert_eq!(title_and_year("Alien (1979)"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("Alien.1979.1080p.BluRay"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("The Thing (1982) [1080p]"), ("The Thing".to_owned(), Some(1982)));
        assert_eq!(title_and_year("Heat"), ("Heat".to_owned(), None));
        assert_eq!(title_and_year("1917 (2019)"), ("1917".to_owned(), Some(2019)));
    }

    #[test]
    fn episodes_and_seasons() {
        assert_eq!(episode_of("tv/Show/Show - S01E02 - Pilot.mkv"), Some((Some(1), 2)));
        assert_eq!(episode_of("tv/Show/show.s1e10.mkv"), Some((Some(1), 10)));
        assert_eq!(episode_of("tv/Show/Show 2x05.mkv"), Some((Some(2), 5)));
        assert_eq!(episode_of("tv/Show/Season 2/05 - Title.mkv"), Some((None, 5)));
        assert_eq!(episode_of("tv/Show/Season 1/Pilot.mkv"), None);
        let season = |folder: &str| naming::tv::parse_season_path(&format!("tv/Show/{folder}"), Some("tv/Show"), true, true).season;
        assert_eq!(season("Season 1"), Some(1));
        assert_eq!(season("Saison 02"), Some(2));
        assert_eq!(season("S03"), Some(3));
        assert_eq!(season("Specials"), Some(0));
        assert_eq!(season("Bonus"), None);
    }

    #[test]
    fn episode_names_without_nfo() {
        let files = [(0, "tv", "tv/Show/Season 1/Show - 03 [720p].mkv"), (1, "tv", "tv/Show/Season 1/Show - 03 [1080p].mkv")];
        assert_eq!(version_names(&files), ["Episode 3", "Episode 3"]);
    }

    #[test]
    fn probe_becomes_media() {
        let probe = json!({
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080, "avg_frame_rate": "24000/1001", "disposition": { "default": 1 } },
                { "index": 1, "codec_type": "audio", "codec_name": "eac3", "channels": 6, "tags": { "language": "fre" }, "disposition": { "default": 1, "original": 1 } }
            ],
            "chapters": [{ "start_time": "0.000000", "tags": { "title": "Intro" } }],
            "format": { "duration": "7020.4" }
        });
        let (media, runtime) = media_from_probe(&probe, "mkv");
        assert_eq!(runtime, Some(7020));
        assert_eq!(media.streams[0].kind, "Video");
        assert_eq!(media.streams[0].codec.as_deref(), Some("hevc"));
        assert!((media.streams[0].average_frame_rate.unwrap() - 23.976).abs() < 0.001);
        assert_eq!(media.streams[1].kind, "Audio");
        assert!(media.streams[1].is_default && media.streams[1].is_original && !media.streams[0].is_original);
        assert_eq!(media.streams[1].language.as_deref(), Some("fre"));
        assert_eq!(media.chapters[0].start_seconds, 0.0);
        assert_eq!(media.chapters[0].name.as_deref(), Some("Intro"));
        assert_eq!(media.bitrate, Some(640_000), "no format bitrate: the sum of the tracks, the eac3 one estimated");
    }

    #[test]
    fn dolby_vision_record_and_hdr10_plus_are_read() {
        let record = json!({ "side_data_type": "DOVI configuration record", "dv_version_major": 1, "dv_version_minor": 0, "dv_profile": 8, "dv_level": 6,
            "rpu_present_flag": 1, "el_present_flag": 0, "bl_present_flag": 1, "dv_bl_signal_compatibility_id": 1 });
        let video = json!({ "index": 0, "codec_type": "video", "codec_name": "hevc", "codec_tag_string": "[0][0][0][0]", "side_data_list": [record] });
        let frame = json!({ "stream_index": 0, "side_data_list": [{ "side_data_type": "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)" }] });
        let (media, _) = media_from_probe(&json!({ "streams": [video], "frames": [frame] }), "mkv");
        let v = &media.streams[0];
        assert_eq!((v.dv_profile, v.dv_level, v.dv_bl_signal_compatibility_id, v.el_present_flag), (Some(8), Some(6), Some(1), Some(0)));
        assert_eq!((v.codec_tag.as_deref(), v.hdr10_plus_present_flag), (None, Some(true)));
    }

    #[test]
    fn bitrates_are_filled_as_jellyfin_does() {
        let video = json!({ "codec_type": "video", "codec_name": "h264" });
        let eac3 = json!({ "codec_type": "audio", "codec_name": "eac3", "channels": 6 });
        let srt = json!({ "codec_type": "subtitle", "codec_name": "subrip", "tags": { "BPS-eng": "90" } });
        let (media, _) = media_from_probe(&json!({ "streams": [video, eac3, srt], "format": { "bit_rate": "8000000" } }), "mkv");
        let rates: Vec<_> = media.streams.iter().map(|s| s.bit_rate).collect();
        assert_eq!((media.bitrate, rates), (Some(8_000_000), vec![Some(7_360_000), Some(640_000), None]));
        let tagged = json!({ "codec_type": "video", "tags": { "NUMBER_OF_BYTES-eng": "1000000", "DURATION-eng": "00:00:08.000000000" } });
        let (media, _) = media_from_probe(&json!({ "streams": [tagged] }), "mkv");
        assert_eq!((media.streams[0].bit_rate, media.bitrate), (Some(1_000_000), Some(1_000_000)));
    }

    #[test]
    fn stacked_parts_and_versions_are_grouped() {
        assert_eq!(part_of("Film cd1"), Some(("Film", 1)));
        assert_eq!(part_of("Film.Part.2"), Some(("Film", 2)));
        assert_eq!(part_of("Film-DVD3"), Some(("Film", 3)));
        assert_eq!(part_of("Film2"), None);
        assert_eq!(part_of("cd1"), None);
        assert_eq!(part_of("Film (2020)[dvd b]"), Some(("Film (2020)", 2)));
        assert_eq!(version_label("Film (2020) - 4K", "Film (2020)"), Some("4K"));
        assert_eq!(version_label("film (2020)-1080p", "Film (2020)"), Some("1080p"));
        assert_eq!(version_label("Film (2020)", "Film (2020)"), Some(""));
        assert_eq!(version_label("Film (2020) 4K", "Film (2020)"), None);
        assert_eq!(group_key("movies", "movies/Film (2020)/Film cd2.mkv", false).0, group_key("movies", "movies/Film (2020)/Film cd1.mkv", false).0);
        assert_eq!(group_key("movies", "movies/Film (2020)/Film (2020) - 4K.mkv", false).0, group_key("movies", "movies/Film (2020)/Film (2020).mkv", false).0);
        assert_ne!(group_key("movies", "movies/Film (2020)/Film (2020) - 4K.mkv", false).0, group_key("movies", "movies/Heat (1995)/Heat (1995) - 4K.mkv", false).0);
        let rank = |f: &str| group_key("movies", &format!("movies/Film (2020)/Film (2020){f}.mkv"), false).1;
        assert!(rank("") < rank(" - 1080p") && rank(" - 1080p") < rank(" - 720p") && rank(" - 720p") < rank(" - Director's Cut"));
    }

    #[test]
    fn aspect_ratios_are_named() {
        let ratio = |v: serde_json::Value| super::aspect_ratio(&v);
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "960:409" })).as_deref(), Some("2.35:1"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "0:1", "width": 1920, "height": 1080 })).as_deref(), Some("16:9"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "2:1" })).as_deref(), Some("2:1"));
    }
}
