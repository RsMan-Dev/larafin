use laravel::db::{Transaction, Driver};
use laravel::str::Uuid;

use crate::models::{Item, Stored};

/// The frame of each item's first video stream, kept beside it for the resolution filters, filled from the media documents.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("width").nullable();
        table.integer("height").nullable();
    }).await?;
    tx.query("CREATE INDEX items_width_height_index ON items (width, height)").statement().await?;
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET width = $1, height = $2 WHERE id = $3"
    } else {
        "UPDATE items SET width = ?, height = ? WHERE id = ?"
    };
    for row in tx.query("SELECT i.id, d.data AS media FROM items i JOIN documents d ON d.id = i.media_id").select().await? {
        let (id, media): (Uuid, Stored) = (row.try_get("id")?, row.try_get("media")?);
        let (width, height) = Item::media_frame(Some(&media));
        tx.query(update).bind(width).bind(height).bind(id).statement().await?;
    }
    Ok(())
}
