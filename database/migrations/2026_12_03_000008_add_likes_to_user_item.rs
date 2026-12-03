use laravel::db::AnyTransaction;

/// Thumbs up or down from the client; null when the user never rated the item.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("user_item", |table| {
        table.boolean("likes").nullable();
    })
    .await
}
