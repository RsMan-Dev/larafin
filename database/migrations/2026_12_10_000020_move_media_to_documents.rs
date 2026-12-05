use laravel::db::{AnyTransaction, Driver};
use laravel::str::Uuid;

use crate::models::{Item, Stored};

/// Moves each item's `media` JSON to its own document row, so a list of items never reads it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().create("documents", |table| {
        table.id();
        table.json("data");
    }).await?;
    tx.schema().alter("items", |table| {
        table.foreign_id("media_id").nullable().unique().references("documents");
        table.big_integer("duration_ticks").nullable();
    }).await?;
    let (insert, update) = if tx.driver() == Driver::Postgres {
        ("INSERT INTO documents (data) VALUES ($1) RETURNING id", "UPDATE items SET media_id = $1, duration_ticks = $2 WHERE id = $3")
    } else {
        ("INSERT INTO documents (data) VALUES (?) RETURNING id", "UPDATE items SET media_id = ?, duration_ticks = ? WHERE id = ?")
    };
    for row in tx.query("SELECT id, media FROM items WHERE media IS NOT NULL").select().await? {
        let (id, media): (Uuid, Stored) = (row.try_get("id")?, row.try_get("media")?);
        let duration_ticks = Item::media_columns(Some(&media)).3;
        let document: i64 = tx.query(insert).bind(media).select().await?[0].try_get("id")?;
        tx.query(update).bind(document).bind(duration_ticks).bind(id).statement().await?;
    }
    tx.schema().alter("items", |table| {
        table.drop_column("media");
    }).await?;
    Ok(())
}
