use laravel::db::{Driver, Transaction};

/// MySQL and MariaDB (10.6+) get the `item_values` rows that the migration creating the table only wrote for Postgres
/// and SQLite: written again whole, as items saved since then already have theirs.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !matches!(tx.driver(), Driver::MySql | Driver::MariaDb) {
        return Ok(());
    }
    tx.query("DELETE FROM item_values").statement().await?;
    tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'tag', j.value FROM items, JSON_TABLE(items.tags, '$[*]' COLUMNS (value VARCHAR(255) PATH '$')) AS j WHERE JSON_TYPE(items.tags) = 'ARRAY' AND j.value IS NOT NULL").statement().await?;
    tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'studio', j.value FROM items, JSON_TABLE(items.studios, '$[*]' COLUMNS (value VARCHAR(255) PATH '$')) AS j WHERE JSON_TYPE(items.studios) = 'ARRAY' AND j.value IS NOT NULL").statement().await?;
    Ok(())
}
