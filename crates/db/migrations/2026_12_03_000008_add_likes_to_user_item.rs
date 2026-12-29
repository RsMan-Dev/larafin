use laravel::db::Transaction;

/// Thumbs up or down from the client; null when the user never rated the item.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("user_item", |table| {
        table.boolean("likes").nullable();
    })
    .await
}
