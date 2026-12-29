//! `DELETE /Items`: removes items and their files, for users whose policy allows content deletion.

use std::path::Path;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::jellyfin::resources;
use crate::jellyfin::live_tv::recorder;
use crate::models::{Item, Library, PlaylistUser, Recording, User, disk_file, media_file};

use super::versions::Ids;

/// Jellyfin's rule: `EnableContentDeletion`, or the item's library listed in `EnableContentDeletionFromFolders`.
pub fn allowed(user: &User, item: &Item) -> bool {
    let policy = resources::policy(user);
    policy.enable_content_deletion
        || item.library_id.is_some_and(|l| policy.enable_content_deletion_from_folders.iter().any(|f| resources::parse_id(f) == Some(l)))
}

/// Jellyfin's `CanDelete(user)`: a playlist's owner or an admin; a collection's managers; otherwise [`allowed`].
pub async fn can_delete(user: &User, item: &Item) -> laravel::Result<bool> {
    Ok(match item.kind.as_str() {
        "Playlist" => user.is_admin || PlaylistUser::first_where(PlaylistUser::playlist_id.eq(item.id) & PlaylistUser::user_id.eq(user.id)).await?.is_some_and(|row| row.is_owner),
        "BoxSet" => user.is_admin || resources::policy(user).enable_collection_management,
        _ => allowed(user, item),
    })
}

/// `DELETE /Items?ids=`: 404 for an item the user cannot see, 401 for one they may not delete, as Jellyfin.
pub async fn destroy_many(Authenticated(user): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<NoContent> {
    let ids: Vec<Uuid> = larafin_media_source::csv(&q.ids).iter().map(|i| resources::parse_id(i).or_abort(404)).collect::<laravel::Result<_>>()?;
    let items = Item::query().filter(Item::id.is_in(&ids)).get().await?;
    if items.len() != ids.len() {
        return Err(laravel::abort(404));
    }
    for item in &items {
        super::items::may_see(&user, item).await?.then_some(()).or_abort(404)?;
        if !can_delete(&user, item).await? {
            return Err(laravel::abort(401));
        }
    }
    for item in items {
        remove(item, true).await?;
    }
    Ok(NoContent)
}

/// `DELETE /Items/{id}`
pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    destroy_many(user, Query(Ids { ids: id })).await
}

/// The item, everything under it, and their files: a series' folder, or a video with the files named after it.
/// A video whose folder holds nothing else takes the folder with it, but never a library's root.
/// `files` false only drops the rows, as Jellyfin's `DeleteFileLocation = false`.
pub(crate) async fn remove(item: Item, files: bool) -> laravel::Result<()> {
    let mut all = vec![item];
    let mut frontier = vec![all[0].id];
    while !frontier.is_empty() {
        let children = Item::query().filter(Item::parent_id.is_in(&frontier) | Item::series_id.is_in(&frontier)).get().await?;
        let children: Vec<Item> = children.into_iter().filter(|c| all.iter().all(|a| a.id != c.id)).collect();
        frontier = children.iter().map(|c| c.id).collect();
        all.extend(children);
    }
    // A recording is its item: its row goes with it, and a recording still running is stopped first.
    let paths: Vec<String> = all.iter().filter_map(|i| i.path.clone()).collect();
    for recording in Recording::query().filter(Recording::path.is_in(&paths)).get().await? {
        if let Some(timer_id) = recording.timer_id {
            recorder::stop(timer_id).await?;
        }
        recording.delete().await?;
    }
    for item in &all {
        let Some(path) = item.path.as_deref().filter(|_| files) else { continue };
        let file = disk_file("media", path)?;
        // A disc goes whole: its structure's folder, which holds nothing else.
        let disc = larafin_disc::kind(path).and_then(|_| larafin_disc::folder(&file));
        if let Some(disc) = disc {
            tokio::fs::remove_dir_all(disc).await?;
            // The film's folder goes too when only what came with the disc is left in it.
            if let Some(film) = disc.parent() {
                let left = |name: &str| ["AUDIO_TS", "CERTIFICATE"].contains(&name) || sidecar(name);
                if names_in(film).await?.iter().all(|name| left(name)) && below_library(item, film).await? {
                    tokio::fs::remove_dir_all(film).await?;
                }
            }
        } else if tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_dir()) {
            tokio::fs::remove_dir_all(&file).await?;
        } else if let (Some(dir), Some(stem)) = (file.parent(), file.file_stem().map(|s| s.to_string_lossy().into_owned())) {
            let own = file.file_name().map(|n| n.to_string_lossy().into_owned());
            // As Jellyfin, only sidecars go along: `S01E01-E02.mkv` is another item, not a file of `S01E01.mkv`.
            let linked = |name: &str| Some(name) == own.as_deref() || name == stem || ((name.starts_with(&format!("{stem}.")) || name.starts_with(&format!("{stem}-"))) && sidecar(name));
            let names = names_in(dir).await.unwrap_or_default();
            if !names.is_empty() && names.iter().all(|n| linked(n)) && below_library(item, dir).await? {
                tokio::fs::remove_dir_all(dir).await?;
            } else {
                for name in names.iter().filter(|n| linked(n)) {
                    tokio::fs::remove_file(dir.join(name)).await?;
                }
            }
        }
    }
    let ids: Vec<Uuid> = all.iter().map(|i| i.id).collect();
    let series: Vec<Uuid> = all.iter().filter(|i| matches!(i.kind.as_str(), "Season" | "Episode")).filter_map(|i| i.series_id.or(i.parent_id)).collect();
    Item::destroy(ids).await?;
    crate::jellyfin::episode_order::rebuild(Item::kind.eq("Episode") & Item::series_id.is_in(&series)).await?;
    Ok(())
}

/// Files deleted with their media file, as Jellyfin's `GetLocalMetadataFilesToDelete`.
const SIDECARS: [&str; 24] = ["nfo", "xml", "srt", "vtt", "sub", "sup", "idx", "txt", "edl", "bif", "smi", "ttml", "lrc", "elrc", "ass", "ssa", "jpg", "jpeg", "png", "webp", "gif", "bmp", "tbn", "svg"];

async fn names_in(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut entries = tokio::fs::read_dir(dir).await?;
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
}

fn sidecar(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| SIDECARS.contains(&ext.to_lowercase().as_str()))
}

/// Whether `dir` lies strictly inside one of the item's library folders.
async fn below_library(item: &Item, dir: &Path) -> laravel::Result<bool> {
    let library = match item.library_id {
        Some(id) => Library::find(id).await?,
        None => None,
    };
    Ok(library.iter().flat_map(|l| l.paths.iter()).filter_map(|p| media_file(p).ok()).any(|root| dir != root && dir.starts_with(&root)))
}
