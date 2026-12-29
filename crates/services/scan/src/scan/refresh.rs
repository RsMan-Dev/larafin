//! Keeping the items a scan already has up to date: a stack's parts, a file replaced, the pictures beside each item, and the episode's end.

use std::collections::{HashMap, HashSet};

use laravel::model::update;
use laravel::storage;
use laravel::str::Uuid;

use super::media::media_of;
use super::names::{ending_of, part_of, stored_files};
use super::walk::Counts;
use larafin_db::{Item, LazyJson, Library};

/// Reads again an item whose parts changed, whose file was replaced (another size, or written since the item was),
/// or that ffprobe could not read the last time.
pub(crate) async fn reprobe_if_stale(ffprobe: &str, item: &mut Item, files: &[&str], counts: &mut Counts) -> laravel::Result<()> {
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
        size += if larafin_disc::kind(file).is_some() { larafin_disc::size(&larafin_db::disk_file("media", file)?) } else { meta.size as i64 };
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
pub(crate) async fn refresh_images(listed: &HashSet<&str>, found: &[(&str, String)], items: &mut [Item]) -> laravel::Result<()> {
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
            let images = crate::artwork::merge(crate::artwork::season_images(listed, series, dir.as_deref(), number), item.images.as_deref().map(Vec::as_slice));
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
            "Series" => crate::artwork::folder_images(listed, &path, false),
            "Episode" => crate::artwork::file_images(listed, dir, stem),
            "Movie" | "MusicVideo" | "Video" => {
                let folder = if dir != *root { crate::artwork::folder_images(listed, dir, true) } else { Vec::new() };
                crate::artwork::complete(folder, crate::artwork::file_images(listed, dir, part_of(stem).map_or(stem, |(base, _)| base)))
            }
            _ => continue,
        };
        let images = crate::artwork::merge(pictures, item.images.as_deref().map(Vec::as_slice));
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

