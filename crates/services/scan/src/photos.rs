//! Scans the photo libraries: a folder holding images becomes a PhotoAlbum, each image a Photo of it.

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::model::{create, update};
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::tz::TimeZone;

use crate::scan::{Counts, prune};
use larafin_db::{Image, Item, LazyJson, Library, PhotoInfo, media_file};

pub(crate) const EXTENSIONS: [&str; 9] = ["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "tif", "tiff"];

/// Adds the albums, photos and videos of a photo library that have no item yet, then removes the photos and videos whose
/// files are gone and the albums left empty.
pub(crate) async fn scan_photos(library: &Library, ffprobe: &str, found: &[(&str, String)], items: &mut Vec<Item>) -> laravel::Result<Counts> {
    let rules = larafin_db::current_sort_rules().await?;
    let mut counts = Counts::default();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| i.kind == "Photo" || i.kind == "Video").filter_map(|i| i.path.clone()).collect();
    let mut ids: HashMap<String, Uuid> = items.iter().filter(|i| i.kind == "PhotoAlbum").filter_map(|i| Some((i.path.clone()?, i.id))).collect();
    let disk = storage::disk("media")?;
    // Jellyfin's `EnablePhotos` off: the pictures of a home videos library are not photos, its videos stay.
    let photos = library.options.as_ref().is_none_or(|o| crate::embedded::flag(o, "EnablePhotos", true));
    let picture = |f: &str| photos && is_photo(f);
    // Shallow folders first, so an album's parent album exists when the album is made.
    let folders: BTreeSet<(usize, &str)> = found.iter().filter(|(r, f)| (picture(f) || crate::scan::is_video(f)) && dir_of(f) != *r).map(|(_, f)| (dir_of(f).matches('/').count(), dir_of(f))).collect();
    for (_, dir) in folders {
        if ids.contains_key(dir) {
            continue;
        }
        let mut parent = None;
        let mut up = dir;
        while let Some((above, _)) = up.rsplit_once('/') {
            if let Some(id) = ids.get(above) {
                parent = Some(*id);
                break;
            }
            up = above;
        }
        let name = dir.rsplit('/').next().unwrap_or(dir).to_owned();
        let album = create!(Item { library_id: library.id, kind: "PhotoAlbum", parent_id: parent, name: name.clone(), sort_name: rules.key(&name), path: dir.to_owned() }).await?;
        ids.insert(dir.to_owned(), album.id);
        items.push(album);
    }

    for (_, file) in found.iter().filter(|(_, f)| picture(f) && !known.contains(f.as_str())) {
        let size = disk.size(file).await? as i64;
        let name = crate::scan::stem_of(file).to_owned();
        let facts = facts_of(file).await;
        let mut image = Image { kind: "Primary".to_owned(), disk: "media".to_owned(), path: file.clone(), width: facts.width, height: facts.height, ..Default::default() };
        image.stamp();
        let taken = facts.taken.map(|t| t.to_zoned_datetime(TimeZone::UTC));
        let created = match facts.taken {
            Some(at) => at,
            None => crate::scan::modified_at(file).await,
        };
        let photo = create!(Item { library_id: library.id, kind: "Photo", parent_id: ids.get(dir_of(file)).copied(), name: name.clone(), sort_name: rules.key(&name), path: file.clone(), size: size, images: Some(LazyJson::from(vec![image])), overview: facts.comment, premiere_date: taken.as_ref().map(|z| z.date()), year: taken.as_ref().map(|z| i32::from(z.year())), created_at: created, photo: (facts.info != PhotoInfo::default()).then_some(LazyJson::from(facts.info)) }).await?;
        counts.added += 1;
        counts.added_ids.push(photo.id);
        items.push(photo);
    }

    for (_, file) in found.iter().filter(|(_, f)| crate::scan::is_video(f) && !known.contains(f.as_str())) {
        let (media, runtime, size, title, _) = crate::scan::media_of(ffprobe, library, &[file.as_str()]).await?;
        let name = title.unwrap_or_else(|| crate::scan::stem_of(file).to_owned());
        let created = crate::scan::modified_at(file).await;
        let mut video = create!(Item { library_id: library.id, kind: "Video", parent_id: ids.get(dir_of(file)).copied(), name: name.clone(), sort_name: rules.key(&name), path: file.clone(), size: size, runtime_seconds: runtime, created_at: created }).await?;
        video.save_media(media).await?;
        counts.added += 1;
        counts.added_ids.push(video.id);
    }

    // Jellyfin draws an album's picture from its photos: here the first one, sub-albums included.
    for album in items.iter().filter(|i| i.kind == "PhotoAlbum").map(|a| (a.id, a.path.clone().unwrap_or_default(), cover_path(a))).collect::<Vec<_>>() {
        let (id, dir, current) = album;
        if current.as_deref().is_some_and(|p| listed.contains(p)) {
            continue;
        }
        let first = items.iter().filter(|i| i.kind == "Photo" && i.path.as_deref().is_some_and(|p| listed.contains(p) && p.starts_with(&format!("{dir}/")))).min_by(|a, b| a.path.cmp(&b.path));
        let Some(image) = first.and_then(|p| p.images.as_deref()?.first().cloned()) else { continue };
        if let Some(album) = items.iter_mut().find(|i| i.id == id) {
            update!(album { images: Some(LazyJson::from(vec![image])) }).await?;
        }
    }

    // An unmounted share lists nothing: only roots that listed a file may lose photos.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| (i.kind == "Photo" || i.kind == "Video") && i.path.as_deref().is_some_and(|p| !listed.contains(p) && live.iter().any(|root| p.starts_with(&format!("{root}/")))))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        counts.removed = Item::destroy(gone.clone()).await?;
        counts.removed_ids = gone;
        prune(library, "PhotoAlbum", &HashSet::new()).await?;
    }
    Ok(counts)
}

/// The size, comment and EXIF of a photo file, read off the async threads; empty when the file cannot be read.
pub(crate) async fn facts_of(file: &str) -> crate::exif::Facts {
    let Ok(path) = media_file(file) else { return crate::exif::Facts::default() };
    tokio::task::spawn_blocking(move || crate::exif::read(&path)).await.unwrap_or_default()
}

pub(crate) fn cover_path(album: &Item) -> Option<String> {
    album.images.as_deref()?.first().map(|i| i.path.clone())
}

/// The folder of a file, as a path below the disk root.
pub(crate) fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(crate) fn is_photo(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}
