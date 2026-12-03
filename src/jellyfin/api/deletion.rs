//! `DELETE /Items`: removes items and their files, for users whose policy allows content deletion.

use std::path::Path;

use laravel::prelude::*;
use laravel::str::Uuid;

use crate::jellyfin::resources;
use crate::models::{Item, Library, User, media_file};

#[laravel::query]
pub struct Ids {
    ids: Option<String>,
}

/// Jellyfin's rule: `EnableContentDeletion`, or the item's library listed in `EnableContentDeletionFromFolders`.
pub fn allowed(user: &User, item: &Item) -> bool {
    let policy = resources::policy(user);
    policy["enable_content_deletion"] == true
        || item.library_id.is_some_and(|l| policy["enable_content_deletion_from_folders"].as_array().into_iter().flatten().any(|f| f.as_str().and_then(resources::parse_id) == Some(l)))
}

/// `DELETE /Items?ids=`
pub async fn destroy_many(Authenticated(user): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<StatusCode> {
    let ids: Vec<Uuid> = q.ids.unwrap_or_default().split(',').filter(|i| !i.is_empty()).map(|i| resources::parse_id(i).or_abort(404)).collect::<laravel::Result<_>>()?;
    let items = Item::query().filter(Item::id.is_in(&ids)).get().await?;
    if items.len() != ids.len() {
        return Err(laravel::abort(404));
    }
    if !items.iter().all(|i| allowed(&user, i)) {
        return Err(laravel::abort(403));
    }
    for item in items {
        remove(item).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /Items/{id}`
pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    destroy_many(user, Query(Ids { ids: Some(id) })).await
}

/// The item, everything under it, and their files: a series' folder, or a video with the files named after it.
/// A video whose folder holds nothing else takes the folder with it, but never a library's root.
async fn remove(item: Item) -> laravel::Result<()> {
    let mut all = vec![item];
    let mut frontier = vec![all[0].id];
    while !frontier.is_empty() {
        let children = Item::query().filter(Item::parent_id.is_in(&frontier) | Item::series_id.is_in(&frontier)).get().await?;
        let children: Vec<Item> = children.into_iter().filter(|c| all.iter().all(|a| a.id != c.id)).collect();
        frontier = children.iter().map(|c| c.id).collect();
        all.extend(children);
    }
    for item in &all {
        let Some(path) = item.path.as_deref() else { continue };
        let file = media_file(path)?;
        if file.is_dir() {
            tokio::fs::remove_dir_all(&file).await?;
        } else if let (Some(dir), Some(stem)) = (file.parent(), file.file_stem().map(|s| s.to_string_lossy().into_owned())) {
            let linked = |name: &str| name == stem || name.starts_with(&format!("{stem}.")) || name.starts_with(&format!("{stem}-"));
            let names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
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
    Item::query().filter(Item::id.is_in(&ids)).delete().await?;
    Ok(())
}

/// Whether `dir` lies strictly inside one of the item's library folders.
async fn below_library(item: &Item, dir: &Path) -> laravel::Result<bool> {
    let library = match item.library_id {
        Some(id) => Library::find(id).await?,
        None => None,
    };
    Ok(library.iter().flat_map(|l| l.paths.as_array().into_iter().flatten()).filter_map(|p| p.as_str()).filter_map(|p| media_file(p).ok()).any(|root| dir != root && dir.starts_with(&root)))
}
