//! The number of top-level children of each library, cached a minute: the model query has no grouping, so the count is a raw query.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

const LIBRARY_CHILDREN_KEY: &str = "jellyfin.library_children";

/// The number of top-level children per library: the model query has no group_by or aggregate select. Cached a minute;
/// a scan or a library change forgets it.
pub async fn library_children() -> laravel::Result<HashMap<Uuid, i64>> {
    laravel::cache::store("memory")?.remember(LIBRARY_CHILDREN_KEY, 1.minutes(), || async {
        Ok(db::table("items")
            .select(("library_id", col("*").count().alias("children")))
            .filter(col("parent_id").is_null() & col("owner_id").is_null() & !col("library_id").is_null())
            .group_by(["library_id"])
            .get::<LibraryCount>()
            .await?
            .into_iter()
            .map(|c| (c.library_id, c.children))
            .collect::<HashMap<_, _>>())
    }).await
}

/// Forgets the child counts of the libraries, after a scan or a library created or removed.
pub async fn forget_library_children() -> laravel::Result<()> {
    laravel::cache::store("memory")?.forget(LIBRARY_CHILDREN_KEY).await?;
    Ok(())
}

#[derive(db::FromRow)]
struct LibraryCount {
    library_id: Uuid,
    children: i64,
}
