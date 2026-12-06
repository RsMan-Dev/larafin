use laravel::db::{AnyTransaction, Driver, FromRow};

use crate::jellyfin::episode_order;
use crate::models::Item;

/// Each episode's place in its series' listing and in aired order, so a page of episodes reads only its rows.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("listing_position").nullable();
        table.integer("aired_position").nullable();
        table.index(["series_id", "listing_position"]);
    }).await?;
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET listing_position = $1, aired_position = $2 WHERE id = $3"
    } else {
        "UPDATE items SET listing_position = ?, aired_position = ? WHERE id = ?"
    };
    let rows = tx.query("SELECT * FROM items WHERE kind IN ('Season', 'Episode')").select().await?;
    let items = rows.iter().map(Item::from_row).collect::<laravel::Result<Vec<Item>>>()?;
    for (id, listing, aired) in episode_order::order(&items) {
        tx.query(update).bind(listing).bind(aired).bind(id).statement().await?;
    }
    Ok(())
}
