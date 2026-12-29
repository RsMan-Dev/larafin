//! The walk over a library's folders: what a scan adds, rewrites and removes, the counts it keeps, and the `library:scan` command.

use std::collections::{HashMap, HashSet};

use laravel::console::{Console, command};
use laravel::model::create;
use laravel::stream::TryStreamExt;
use laravel::str::Uuid;
use laravel::{db, storage};

use super::add::add_items;
use super::names::{below, is_extra, is_video, stored_files};
use super::refresh::refresh_images;
use super::shows::folder_seasons;
use larafin_db::{Image, Item, Library, LibraryNotice, SeriesProgress};
use larafin_settings::Transcoding;

#[derive(Debug, Default)]
pub struct Counts {
    pub added: u64,
    pub removed: u64,
    /// The items a scan created, rewrote or removed; `announce` tells the open clients of them.
    pub added_ids: Vec<Uuid>,
    pub updated_ids: Vec<Uuid>,
    pub removed_ids: Vec<Uuid>,
}

/// Adds the video files of a library that have no item yet, then removes the items whose files are gone.
pub async fn scan(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
    let counts = Box::pin(scan_library(library, ffprobe)).await?;
    larafin_libraries::forget_library_children().await?;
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
pub(crate) async fn vacuum_items() -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if connection.driver() == db::Driver::Postgres {
        db::query!(connection, "VACUUM (ANALYZE) items").statement().await?;
    }
    Ok(())
}

pub(crate) async fn scan_library(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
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
        return crate::music::scan_music(library, ffprobe, &found, &mut items).await;
    }
    if matches!(library.kind.as_str(), "photos" | "books") {
        let mut items = Item::query().filter(Item::library_id.eq(library.id)).get().await?;
        return match library.kind.as_str() {
            "photos" => crate::photos::scan_photos(library, ffprobe, &found, &mut items).await,
            _ => crate::books::scan_books(library, ffprobe, &found, &items).await,
        };
    }

    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
    let tv = library.kind == "tvshows";
    // A show file must sit in a series folder, not at the library root.
    let videos: Vec<(&str, &str)> = found.iter().filter(|(r, f)| is_video(f) && !is_extra(r, f) && crate::extras::extra_rule(r, f).is_none() && (!tv || below(r, f).contains('/'))).map(|(r, f)| (*r, f.as_str())).collect();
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
        crate::moved::keep_user_data(&items, &gone, &counts.added_ids).await?;
        counts.removed_ids = gone.clone();
        counts.removed = destroy(items.iter().filter(|i| gone.contains(&i.id)).collect()).await?;
        Item::rebuild_languages().await?;
    }
    // Every scan: a season folder that lost its extras goes too.
    let pruned = if tv { prune(library, "Season", &kept).await? } else { 0 };
    if tv && pruned + counts.removed > 0 {
        Box::pin(prune(library, "Series", &kept)).await?;
    }
    Box::pin(crate::extras::scan_extras(library, ffprobe, &found)).await?;
    // Episode order, series progress and planner statistics only move when episodes or items do.
    if counts.added + counts.removed + pruned == 0 && counts.updated_ids.is_empty() {
        return Ok(counts);
    }
    if tv {
        larafin_db::episode_order::rebuild(Item::library_id.eq(library.id)).await?;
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

/// Deletes the items of `kind` in the library that have no child left.
pub(crate) async fn prune(library: &Library, kind: &str, kept: &HashSet<Uuid>) -> laravel::Result<u64> {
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
        larafin_images::forget(image).await?;
    }
    Ok(removed)
}

#[command("library:scan")]
pub(crate) async fn scan_libraries(console: &mut Console) -> laravel::Result<u8> {
    let ffprobe = laravel::config().section::<Transcoding>().ffprobe.clone();
    for library in Library::query().order_by(Library::name).get().await? {
        let counts = scan(&library, &ffprobe).await?;
        // The id lists would flood the console: the counts only.
        console.line(format!("{}: added {}, removed {}", library.name, counts.added, counts.removed));
    }
    Ok(0)
}
