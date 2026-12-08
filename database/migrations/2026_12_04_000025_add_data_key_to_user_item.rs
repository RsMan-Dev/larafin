use laravel::db::Transaction;

/// The `CustomDataKey` of the Jellyfin row a reading state was imported from; null for rows made here.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("user_item", |table| {
        table.string("data_key").nullable();
    })
    .await
}
