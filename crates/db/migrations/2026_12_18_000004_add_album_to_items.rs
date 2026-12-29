use laravel::db::Transaction;

/// The album a music video is in, from its NFO or its tags; null for every other item.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.text("album").nullable();
    })
    .await
}
