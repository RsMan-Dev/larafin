use laravel::db::{Transaction, Driver, FromRow};

use crate::models::Item;

/// Tracks sort by disc and track number, as Jellyfin's; a sort name set by hand stays.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let rules = crate::models::current_sort_rules().await?;
    let update = if tx.driver() == Driver::Postgres { "UPDATE items SET sort_name = $1 WHERE id = $2" } else { "UPDATE items SET sort_name = ? WHERE id = ?" };
    let rows = tx.query("SELECT * FROM items WHERE kind = 'Audio'").select().await?;
    for item in rows.iter().map(Item::from_row).collect::<laravel::Result<Vec<Item>>>()? {
        if item.sort_name == rules.key(&item.name) {
            let sort_name = rules.key_of("Audio", &item.name, item.parent_index_number, item.index_number);
            tx.query(update).bind(sort_name).bind(item.id).statement().await?;
        }
    }
    Ok(())
}
