use laravel::db::AnyTransaction;

/// The `CustomDataKey` of the Jellyfin row a reading state was imported from; null for rows made here.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("user_item", |table| {
        table.string("data_key").nullable();
    })
    .await
}
