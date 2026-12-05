use laravel::db::{AnyTransaction, Driver};
use laravel::str::Uuid;

use crate::models::{Item, Stored};

/// What every listed item shows of its media, kept beside it so a list never reads the `media` JSON.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.string("container").nullable();
        table.boolean("has_subtitles").default(false);
        table.integer("part_count").nullable();
    }).await?;
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET container = $1, has_subtitles = $2, part_count = $3 WHERE id = $4"
    } else {
        "UPDATE items SET container = ?, has_subtitles = ?, part_count = ? WHERE id = ?"
    };
    for row in tx.query("SELECT id, media FROM items WHERE media IS NOT NULL").select().await? {
        let (id, media): (Uuid, Stored) = (row.try_get("id")?, row.try_get("media")?);
        let (container, has_subtitles, part_count, _) = Item::media_columns(Some(&media));
        tx.query(update).bind(container).bind(has_subtitles).bind(part_count).bind(id).statement().await?;
    }
    Ok(())
}
