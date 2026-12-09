use laravel::db::Transaction;

/// Library filters, playlist reads in order, and an item's user data across users had no index to use.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.index(["library_id"]);
    })
    .await?;
    tx.schema().alter("playlist_entries", |table| {
        table.index(["playlist_id", "position"]);
        table.index(["item_id"]);
    })
    .await?;
    tx.schema().alter("user_item", |table| {
        table.index(["item_id"]);
    })
    .await
}
