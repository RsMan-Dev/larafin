use laravel::db;
use laravel::model::model;

use crate::models::Stored;

/// A JSON value kept out of its owner's row: a query of the owner reads it only when it asks (`.with`).
// shortcut: `data` is typed as `Media`, the only kind yet; another kind gets its own model on this table.
#[model]
pub struct Document {
    pub id: i64,
    pub data: Stored,
}

/// Every column that points at a document, by table: what the sweep keeps.
const OWNERS: &[(&str, &str)] = &[("items", "items.media_id")];

impl Document {
    /// Deletes the documents of a deleted owner. One still referenced is kept by its foreign key, and a failure
    /// leaves an orphan the sweep removes: neither must fail the owner's deletion.
    pub async fn release(ids: impl IntoIterator<Item = Option<i64>>) {
        for id in ids.into_iter().flatten() {
            if let Err(error) = Document::query().filter(Document::id.eq(id)).delete().await {
                tracing::warn!(id, %error, "document kept");
            }
        }
    }

    /// Deletes the documents no owner points at: those of owners deleted without their hooks.
    pub async fn sweep() -> laravel::Result<()> {
        let orphans = OWNERS.iter().fold(Document::query(), |query, (table, column)| {
            query.filter(!db::exists(db::table(*table).filter(db::col(*column).eq(db::col("documents.id")))))
        });
        orphans.delete().await?;
        Ok(())
    }
}
