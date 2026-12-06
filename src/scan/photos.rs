//! Scans the photo libraries: a folder holding images becomes a PhotoAlbum, each image a Photo of it.

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::str::Uuid;

use super::{Counts, prune};
use crate::models::{Image, Item, Library};

const EXTENSIONS: [&str; 9] = ["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "tif", "tiff"];

/// Adds the albums, photos and videos of a photo library that have no item yet, then removes the photos and videos whose
/// files are gone and the albums left empty.
pub async fn scan_photos(library: &Library, ffprobe: &str, found: &[(&str, String)], items: &mut Vec<Item>) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| i.kind == "Photo" || i.kind == "Video").filter_map(|i| i.path.clone()).collect();
    let mut ids: HashMap<String, Uuid> = items.iter().filter(|i| i.kind == "PhotoAlbum").filter_map(|i| Some((i.path.clone()?, i.id))).collect();
    let disk = storage::disk("media")?;
    // Shallow folders first, so an album's parent album exists when the album is made.
    let folders: BTreeSet<(usize, &str)> = found.iter().filter(|(r, f)| (is_photo(f) || super::is_video(f)) && dir_of(f) != *r).map(|(_, f)| (dir_of(f).matches('/').count(), dir_of(f))).collect();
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
        let album = create!(Item { library_id: library.id, kind: "PhotoAlbum", parent_id: parent, name: name.clone(), sort_name: Item::sort_key(&name), path: dir.to_owned() }).await?;
        ids.insert(dir.to_owned(), album.id);
        items.push(album);
    }

    for (_, file) in found.iter().filter(|(_, f)| is_photo(f) && !known.contains(f.as_str())) {
        let size = disk.size(file).await? as i64;
        let name = super::stem_of(file).to_owned();
        let image = Image { kind: "Primary".to_owned(), disk: "media".to_owned(), path: file.clone(), ..Default::default() };
        let photo = create!(Item { library_id: library.id, kind: "Photo", parent_id: ids.get(dir_of(file)).copied(), name: name.clone(), sort_name: Item::sort_key(&name), path: file.clone(), size: size, images: Some(db::Json(vec![image])) }).await?;
        counts.added += 1;
        counts.added_ids.push(photo.id);
    }

    for (_, file) in found.iter().filter(|(_, f)| super::is_video(f) && !known.contains(f.as_str())) {
        let (media, runtime, size) = super::media_of(ffprobe, &[file.as_str()]).await?;
        let name = super::stem_of(file).to_owned();
        let mut video = create!(Item { library_id: library.id, kind: "Video", parent_id: ids.get(dir_of(file)).copied(), name: name.clone(), sort_name: Item::sort_key(&name), path: file.clone(), size: size, runtime_seconds: runtime }).await?;
        video.save_media(media).await?;
        counts.added += 1;
        counts.added_ids.push(video.id);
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

/// The folder of a file, as a path below the disk root.
fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn is_photo(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}
