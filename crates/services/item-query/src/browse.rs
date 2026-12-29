//! The studio and genre names that filters and search hints read, cached for a minute.

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Genre, Item, LazyJson};

/// Distinct studio names of the items matching `query`, sorted.
pub async fn studio_names(conds: Vec<db::Condition>) -> laravel::Result<std::collections::BTreeSet<String>> {
    // Deduped here: a distinct over item_values costs Postgres an index probe per item and a collated sort (3x the read).
    let lists: Vec<Option<LazyJson<Vec<String>>>> = conds.into_iter().fold(Item::query(), |q, c| q.filter(c)).filter(!Item::studios.is_null()).pluck(Item::studios).await?;
    Ok(lists.iter().flatten().flat_map(|names| names.iter()).cloned().collect())
}

/// Every studio name, for search hints and `StudioIds`: reading them costs a scan of the items on each request.
// shortcut: a studio added by a scan shows up to a minute late, forget the key on scan if that matters.
pub async fn all_studio_names() -> laravel::Result<std::collections::BTreeSet<String>> {
    laravel::cache::store("memory")?.remember("jellyfin.studio_names", 1.minutes(), || studio_names(Vec::new())).await
}

/// Every genre by id and name, for search hints: Genre has no search key column, so the match runs here.
// shortcut: a genre added by a scan shows up to a minute late, as studios do.
pub async fn all_genres() -> laravel::Result<Vec<(Uuid, String)>> {
    laravel::cache::store("memory")?.remember("jellyfin.genres", 1.minutes(), || async { Ok(Genre::query().get().await?.into_iter().map(|g| (g.id, g.name)).collect()) }).await
}
