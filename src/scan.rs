//! Scans the library folders of the `media` disk: new files become items, vanished files are removed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use laravel::console::{Console, command};
use laravel::db;
use laravel::model::{create, joined, update};
use laravel::storage;
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;
use serde::Serialize;
use serde_json::Value;

use larafin_settings::Transcoding;
use larafin_sockets::Sockets;
use crate::jellyfin::api::edit::sync_genres;
use crate::jellyfin::name_id::name_id;
use crate::jellyfin::strings;
use crate::models::{Image, Item, ItemPerson, LazyJson, Library, LibraryNotice, Media, Person, SeriesProgress, Trailer, media_file};

mod artwork;
pub mod books;
mod disc_media;
mod embedded;
mod exif;
pub mod extras;
pub mod music;
mod moved;
mod music_videos;
pub mod peaks;
pub mod photos;
pub mod probe;
pub mod sidecar;
use larafin_nfo::{Nfo, read_nfo};
pub use probe::{Probe, media_from_probe, probe};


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
    /// Computed by Jellyfin, and always sent: the Android TV app crashes on a message without it. Always false here, since
    /// `announce` sends nothing when the library has no change at all.
    is_empty: bool,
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
fn announce(sockets: &Sockets, library: Uuid, counts: &Counts) {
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
    sockets.send_all("LibraryChanged", change);
}

/// Adds the video files of a library that have no item yet, then removes the items whose files are gone.
pub async fn scan(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
    let counts = Box::pin(scan_library(library, ffprobe)).await?;
    crate::jellyfin::api::items::forget_library_children().await?;
    // A queue worker scans without the sessions' sockets: the server relays the change.
    if !(counts.added_ids.is_empty() && counts.updated_ids.is_empty() && counts.removed_ids.is_empty()) {
        create!(LibraryNotice { library_id: library.id, added: db::Json(counts.added_ids.clone()), updated: db::Json(counts.updated_ids.clone()), removed: db::Json(counts.removed_ids.clone()) }).await?;
    }
    if !(counts.added_ids.is_empty() && counts.updated_ids.is_empty())
        && let Err(error) = vacuum_items().await {
            tracing::warn!(%error, "items not vacuumed");
        }
    Ok(counts)
}

/// Postgres: frees and re-samples the items a scan just wrote. Run outside a transaction, as VACUUM requires.
async fn vacuum_items() -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if connection.driver() == db::Driver::Postgres {
        db::query!(connection, "VACUUM (ANALYZE) items").statement().await?;
    }
    Ok(())
}

/// Tells the open sessions and the extensions what the scans changed, then forgets it; ticks on the server only.
pub async fn relay() -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    for notice in LibraryNotice::query().order_by(LibraryNotice::id).get().await? {
        let counts = Counts { added_ids: notice.added.0.clone(), updated_ids: notice.updated.0.clone(), removed_ids: notice.removed.0.clone(), ..Default::default() };
        announce(&sockets, notice.library_id, &counts);
        // The worker that scanned forgot its own memory cache, not the server's.
        crate::jellyfin::api::items::forget_library_children().await?;
        let changed = LibraryScanned { library: notice.library_id, added: &counts.added_ids, updated: &counts.updated_ids, removed: &counts.removed_ids };
        crate::extensions::calls::dispatch(crate::extensions::EventKind::LibraryScanned, None, None, changed);
        use crate::extensions::EventKind::{ItemAdded, ItemRemoved, ItemUpdated};
        for (kind, ids) in [(ItemAdded, &counts.added_ids), (ItemUpdated, &counts.updated_ids), (ItemRemoved, &counts.removed_ids)] {
            for id in ids {
                crate::extensions::calls::dispatch(kind, None, Some(*id), notice.library_id);
            }
        }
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
    Box::pin(add_items(library, ffprobe, &listed, &videos, &mut items, &mut counts)).await?;
    refresh_images(&listed, &found, &mut items).await?;
    let kept = if tv { Box::pin(folder_seasons(library, &found, &videos, &mut items)).await? } else { HashSet::new() };

    // An unmounted share lists nothing: only roots that listed a file may lose items.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let under_live = |p: &str| live.iter().any(|root| p.starts_with(&format!("{root}/")));
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode" | "MusicVideo" | "Video") && i.path.as_deref().is_some_and(under_live) && stored_files(i).iter().all(|f| !listed.contains(f)))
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
        moved::keep_user_data(&items, &gone, &counts.added_ids).await?;
        counts.removed_ids = gone.clone();
        counts.removed = destroy(items.iter().filter(|i| gone.contains(&i.id)).collect()).await?;
        Item::rebuild_languages().await?;
    }
    // Every scan: a season folder that lost its extras goes too.
    let pruned = if tv { prune(library, "Season", &kept).await? } else { 0 };
    if tv && pruned + counts.removed > 0 {
        Box::pin(prune(library, "Series", &kept)).await?;
    }
    Box::pin(extras::scan_extras(library, ffprobe, &found)).await?;
    // Episode order, series progress and planner statistics only move when episodes or items do.
    if counts.added + counts.removed + pruned == 0 && counts.updated_ids.is_empty() {
        return Ok(counts);
    }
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
    // Bulk-written rows are invisible to the planner until sampled: Postgres estimated 131 rows for 29 000 after an import.
    if matches!(connection.driver(), db::Driver::Sqlite | db::Driver::Postgres) {
        db::query!(connection, "ANALYZE").statement().await?;
    }
    Ok(())
}

type Member<'a> = (i32, &'a str, &'a str);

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
    let mut groups: BTreeMap<(u8, String), Vec<Member>> = BTreeMap::new();
    for &(root, file) in videos {
        let (key, rank) = group_key(root, &larafin_disc::shown(file), tv);
        groups.entry(key).or_default().push((rank, root, file));
    }
    for ((kind, _), mut members) in groups {
        members.sort();
        let root = members[0].1;
        let files: Vec<&str> = members.iter().map(|m| m.2).collect();
        let known = members.iter().find_map(|m| owners.get(m.2).copied());
        if kind == 1 {
            match known {
                Some(n) => reprobe_if_stale(ffprobe, &mut items[n], &files, counts).await?,
                None => {
                    let id = Box::pin(create_item(library, ffprobe, listed, items, root, &files, (None, None))).await?;
                    counts.added += 1;
                    counts.added_ids.push(id);
                }
            }
            continue;
        }
        for m in &members {
            if let Some(&n) = owners.get(m.2).filter(|&&n| stored_files(&items[n]) == [m.2]) {
                Box::pin(reprobe_if_stale(ffprobe, &mut items[n], &[m.2], counts)).await?;
            }
        }
        let mut primary = known.map(|n| items[n].primary_version_id.unwrap_or(items[n].id));
        let names = if tv && members.len() > 1 { version_names(&members).into_iter().map(Some).collect() } else { vec![None; members.len()] };
        for (i, m) in members.iter().enumerate().filter(|(_, m)| !owners.contains_key(m.2)) {
            let id = Box::pin(create_item(library, ffprobe, listed, items, m.1, &[m.2], (primary, names[i].clone()))).await?;
            primary = primary.or(Some(id));
            counts.added += 1;
            counts.added_ids.push(id);
        }
    }
    Ok(())
}

/// Reads again an item whose parts changed, whose file was replaced (another size, or written since the item was),
/// or that ffprobe could not read the last time.
async fn reprobe_if_stale(ffprobe: &str, item: &mut Item, files: &[&str], counts: &mut Counts) -> laravel::Result<()> {
    if item.kind == "Episode" {
        let ending = ending_of(files[0], item.index_number);
        if ending != item.index_number_end {
            update!(item { index_number_end: ending }).await?;
            counts.updated_ids.push(item.id);
        }
    }
    let unprobed = item.media_data().is_none_or(|m| m.streams.is_empty());
    let disk = storage::disk("media")?;
    let (mut size, mut newest) = (0, None);
    for file in files {
        let meta = disk.metadata(file).await?;
        size += if larafin_disc::kind(file).is_some() { larafin_disc::size(&crate::models::disk_file("media", file)?) } else { meta.size as i64 };
        newest = newest.max(meta.last_modified.and_then(|t| laravel::time::Timestamp::try_from(t).ok()));
    }
    let replaced = item.size.is_some_and(|s| s != size) || newest.is_some_and(|t| t > item.updated_at);
    if stored_files(item) != files || replaced || unprobed {
        // A file ffprobe still cannot read is not news.
        if refresh_stack(ffprobe, item.id, files).await? || !unprobed {
            counts.updated_ids.push(item.id);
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
            let images = artwork::merge(artwork::season_images(listed, series, dir.as_deref(), number), item.images.as_deref().map(Vec::as_slice));
            if images.as_ref() != item.images.as_deref() {
                update!(item { images: images.map(LazyJson::from) }).await?;
            }
            continue;
        }
        let Some(path) = item.path.clone() else { continue };
        let Some(root) = roots.iter().find(|r| path.starts_with(&format!("{r}/"))) else { continue };
        let path = larafin_disc::shown(&path);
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
        let images = artwork::merge(pictures, item.images.as_deref().map(Vec::as_slice));
        if images.as_ref() != item.images.as_deref() {
            update!(item { images: images.map(LazyJson::from) }).await?;
        }
    }
    Ok(())
}

/// Rewrites a stack's item for the parts now on disk: the first is its file, the others its `additional_parts`. True
/// when ffprobe read the first part.
pub async fn refresh_stack(ffprobe: &str, id: Uuid, files: &[&str]) -> laravel::Result<bool> {
    let mut item = Item::query().filter(Item::id.eq(id)).first_or_fail().await?;
    let Some(library_id) = item.library_id else { return Ok(false) };
    let library = Library::query().filter(Library::id.eq(library_id)).first_or_fail().await?;
    let (media, runtime, size, ..) = media_of(ffprobe, &library, files).await?;
    update!(item { path: Some(files[0].to_owned()), runtime_seconds: runtime, size: Some(size) }).await?;
    let probed = !media.streams.is_empty();
    item.save_media(media).await?;
    Ok(probed)
}

/// Adds a recording being written as an item of its recordings library: with `series_root` (the folder holding its
/// series folder) an episode under its series and season, else a movie named after its folder.
pub async fn add_recording(library: &Library, ffprobe: &str, file: &str, series_root: Option<&str>, nfos: &[String]) -> laravel::Result<Uuid> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
    let mut shaped = library.clone();
    shaped.kind = if series_root.is_some() { "tvshows" } else { "movies" }.to_owned();
    let listed = nfos.iter().map(String::as_str).collect();
    let id = Box::pin(create_item(&shaped, ffprobe, &listed, &mut items, series_root.unwrap_or(""), &[file], (None, None))).await?;
    if series_root.is_some() {
        crate::jellyfin::episode_order::rebuild(Item::id.eq(id)).await?;
    }
    announce(&sockets, library.id, &Counts { added_ids: vec![id], ..Default::default() });
    Ok(id)
}

/// The season `number` of a series, created when missing.
async fn season_of(library: &Library, items: &mut Vec<Item>, series: Uuid, number: i32, images: Vec<Image>) -> laravel::Result<Uuid> {
    let rules = crate::models::current_sort_rules().await?;
    if let Some(season) = items.iter().find(|i| i.kind == "Season" && i.parent_id == Some(series) && i.index_number == Some(number)) {
        return Ok(season.id);
    }
    // Jellyfin's SeasonResolver: the server's "Season {0}", and the library's season zero name (default "Specials").
    let zero = library.options.as_ref().and_then(|o| o["SeasonZeroDisplayName"].as_str()).filter(|n| !n.trim().is_empty());
    let name = if number == 0 { zero.unwrap_or("Specials").to_owned() } else { strings::server("NameSeasonNumber", &[&number.to_string()]).await? };
    let season = create!(Item { library_id: library.id, kind: "Season", parent_id: series, series_id: series, sort_name: rules.key_of("Season", &name, None, Some(number)), name: name, index_number: number, images: artwork::merge(images, None).map(LazyJson::from) }).await?;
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
        let extras = larafin_naming::EXTRA_RULES.iter().any(|r| r.kind == larafin_naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(&name));
        if extras || with_episodes.contains(&(series_path.clone(), name.clone())) {
            continue;
        }
        if let Some(number) = larafin_naming::tv::parse_season_path(&format!("{series_path}/{name}"), Some(&series_path), true, true).season {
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
async fn create_item(library: &Library, ffprobe: &str, listed: &HashSet<&str>, items: &mut Vec<Item>, root: &str, files: &[&str], (version, name): (Option<Uuid>, Option<String>)) -> laravel::Result<Uuid> {
    let rules = crate::models::current_sort_rules().await?;
    let own = files[0];
    let shown = larafin_disc::shown(own);
    // What the item is named by; its own path stays the disc's index.
    let file = shown.as_str();
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let base = part_of(stem).map_or(stem, |(base, _)| base);
    let (media, runtime, size, title, info) = media_of(ffprobe, library, files).await?;
    if library.kind == "tvshows" {
        let parts: Vec<&str> = below(root, file).split('/').collect();
        let series_path = format!("{root}/{}", parts[0]);
        let series = match items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
            Some(id) => id,
            None => {
                let (name, year) = larafin_naming::tv::resolve_series(&series_path);
                let images = artwork::merge(artwork::folder_images(listed, &series_path, false), None).map(LazyJson::from);
                let series = create!(Item { library_id: library.id, kind: "Series", sort_name: rules.key(&name), name: name, year: year, path: series_path.clone(), images: images }).await?;
                let series = Box::pin(apply_nfo(series, read_nfo_in(listed, &[format!("{series_path}/tvshow.nfo")]))).await?;
                let id = series.id;
                items.push(series);
                id
            }
        };
        let numbers = episode_of(file);
        let folder = (parts.len() > 2).then(|| larafin_naming::tv::parse_season_path(dir, Some(&series_path), true, true).season).flatten();
        let number = numbers.and_then(|(season, _)| season).or(folder).unwrap_or(1);
        let images = artwork::season_images(listed, &series_path, (parts.len() > 2).then_some(dir), number);
        let season = Box::pin(season_of(library, items, series, number, images)).await?;
        let name = name.or(title).unwrap_or_else(|| base.to_owned());
        let index = numbers.map(|(_, e)| e);
        let nfo_path = format!("{}.nfo", file.rsplit_once('.').map_or(file, |(stem, _)| stem));
        let created = modified_at(own).await;
        let mut episode = create!(Item { library_id: library.id, kind: "Episode", parent_id: season, series_id: series, parent_index_number: number, index_number: index, index_number_end: ending_of(file, index), sort_name: rules.key_of("Episode", &name, Some(number), index), name: name, path: own.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: artwork::merge(artwork::file_images(listed, dir, stem), None).map(LazyJson::from), created_at: created }).await?;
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
    let images = artwork::merge(artwork::complete(folder, artwork::file_images(listed, dir, base)), None).map(LazyJson::from);
    let created = modified_at(own).await;
    let mut item = create!(Item { library_id: library.id, kind: music_videos::kind(library, dir == root), sort_name: rules.key(&name), name: name, year: year, path: own.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: images, created_at: created }).await?;
    item.save_media(media).await?;
    Ok(music_videos::enrich(apply_nfo(item, nfo).await?, &info, library.options.as_ref().unwrap_or(&Value::Null), &format!("{dir}/{base}.nfo")).await?.id)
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
async fn media_of(ffprobe: &str, library: &Library, files: &[&str]) -> laravel::Result<(Media, Option<i32>, i64, Option<String>, Probe)> {
    let disk = storage::disk("media")?;
    let options = library.options.as_ref().unwrap_or(&Value::Null);
    let (mut media, mut runtime, mut size, mut title, mut first) = (Media::default(), None::<i32>, 0i64, None, Probe::default());
    for (n, part) in files.iter().enumerate() {
        size += match larafin_disc::kind(part) {
            Some(_) => larafin_disc::size(&crate::models::disk_file("media", part)?),
            None => disk.size(part).await? as i64,
        };
        let info = probe(ffprobe, &media_file(part)?, true).await.unwrap_or_default();
        let (m, r) = if n == 0 { read_media(ffprobe, part, &info).await } else { media_from_probe(&info, &extension(part)) };
        if n == 0 {
            media = m;
            title = embedded::title(options, &info);
            first = info;
        }
        runtime = runtime.zip(r).map(|(a, b)| a + b).or(runtime.or(r));
    }
    // A single video file's peak bitrates, from its Matroska index; a stack's parts are not one stream, so they have none.
    if files.len() == 1
        && larafin_disc::kind(files[0]).is_none()
        && media.streams.iter().any(|s| s.kind == "Video")
        && let Ok(path) = media_file(files[0])
        && let Some(peaks) = peaks::read_blocking(path).await
    {
        peaks.apply(&mut media);
    }
    embedded::filter_subtitles(options, &mut media);
    if files.len() > 1 {
        media.duration_ticks = None;
    }
    media.additional_parts = files[1..].iter().map(|f| f.to_string()).collect();
    Ok((media, runtime, size, title, first))
}

/// One file read by ffprobe: its `media`, sidecar subtitles first, and its runtime. An unreadable file is an error.
pub(crate) async fn media_of_file(ffprobe: &str, options: &Value, path: &str) -> laravel::Result<(Media, Option<i32>)> {
    let info = probe(ffprobe, &media_file(path)?, true).await?;
    let (mut media, runtime) = read_media(ffprobe, path, &info).await;
    embedded::filter_subtitles(options, &mut media);
    Ok((media, runtime))
}

async fn read_media(ffprobe: &str, path: &str, info: &Probe) -> (Media, Option<i32>) {
    let (mut media, runtime) = media_from_probe(info, &extension(path));
    if let Some(kind) = larafin_disc::kind(path)
        && let Some(title) = crate::models::disk_file("media", path).ok().and_then(|index| larafin_disc::title(&index))
    {
        disc_media::complete(&mut media, &title, kind);
    }
    sidecar::prepend(&mut media, sidecar::external_subtitles(ffprobe, &larafin_disc::shown(path)).await);
    (media, runtime)
}

fn extension(path: &str) -> String {
    path.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase())
}

/// Writes what a NFO says over an item, with its genres, studios and cast. Without a NFO the item is returned as it is.
async fn apply_nfo(mut item: Item, nfo: Option<Nfo>) -> laravel::Result<Item> {
    let rules = crate::models::current_sort_rules().await?;
    if item.lock_data {
        return Ok(item);
    }
    let Some(nfo) = nfo else { return Ok(item) };
    let name = nfo.title.clone().unwrap_or_else(|| item.name.clone());
    let sort_name = match &nfo.sort_title {
        Some(forced) => rules.key(forced),
        None => rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number),
    };
    let year = nfo.year.or(item.year);
    let premiere = nfo.premiere.or(item.premiere_date);
    let runtime = nfo.runtime_minutes.map(|m| m * 60).or(item.runtime_seconds);
    let studios = (!nfo.studios.is_empty()).then(|| LazyJson::from(nfo.studios.clone()));
    let provider_ids = (!nfo.provider_ids.is_empty()).then(|| LazyJson::from(nfo.provider_ids.iter().cloned().collect::<BTreeMap<_, _>>()));
    let trailers = item.remote_trailers.take().or_else(|| nfo.trailer.map(|url| LazyJson::from(vec![Trailer { url, name: Some("Trailer".to_owned()), language: None }])));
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
    item.people().attach(cast).await?;
    laravel::search::sync(item).await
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
    if dir != root
        && let Some(label) = version_label(stem, folder) {
            // As Jellyfin's VideoListResolver: the plain name, then resolutions ("1080p") highest first, then the rest.
            let height = label.strip_suffix(['p', 'i', 'P', 'I']).and_then(|h| h.parse::<i32>().ok()).filter(|h| (1..10_000).contains(h));
            let rank = if label.is_empty() { 0 } else { height.map_or(20_000, |h| 10_000 - h) };
            return ((2, dir.to_owned()), rank);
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
    larafin_naming::VIDEO_FILE_STACKING_RULES.iter().find_map(|rule| {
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
    let images: Vec<Image> = items.iter().flat_map(|i| i.images.as_deref().map_or(&[][..], Vec::as_slice)).cloned().collect();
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

/// Title and year of a movie name, as Jellyfin's `ParseName`: "Alien (1979)" and "Alien.1979.1080p" both give
/// ("Alien", Some(1979)).
pub fn title_and_year(name: &str) -> (String, Option<i32>) {
    let (title, year) = larafin_naming::video::clean_date_time(name);
    (larafin_naming::video::clean_string(&title).unwrap_or(title), year)
}

/// Season and episode numbers of a show file, by Jellyfin's episode expressions: "Show/Season 2/05 - Title.mkv"
/// gives (None, 5), the season then coming from the folder.
pub fn episode_of(file: &str) -> Option<(Option<i32>, i32)> {
    let found = larafin_naming::tv::resolve_episode(&format!("/{file}"), false, None, None, None, true)?;
    Some((found.season, found.episode?))
}

/// The last episode of a file naming a range (`S01E01-E02`), when it is past `index`.
fn ending_of(file: &str, index: Option<i32>) -> Option<i32> {
    let ending = larafin_naming::tv::resolve_episode(&format!("/{file}"), false, None, None, None, true)?.ending_episode?;
    (ending > index?).then_some(ending)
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

/// A video file Jellyfin lists; a DVD or Blu-ray folder structure is one, by its index file.
fn is_video(file: &str) -> bool {
    larafin_disc::kind(file).is_some() || larafin_naming::video::is_video_file(file) && !larafin_disc::holds(file)
}

/// Trailers, samples and bonus clips, by Jellyfin's extra rules, or anywhere below an extras folder.
fn is_extra(root: &str, file: &str) -> bool {
    let mut folders = below(root, file).rsplit('/').skip(1);
    larafin_naming::video::extra_info(file, root).is_some() || folders.any(|d| larafin_naming::EXTRA_RULES.iter().any(|r| r.kind == larafin_naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(d)))
}

#[cfg(test)]
mod tests {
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
        let season = |folder: &str| larafin_naming::tv::parse_season_path(&format!("tv/Show/{folder}"), Some("tv/Show"), true, true).season;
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

}
