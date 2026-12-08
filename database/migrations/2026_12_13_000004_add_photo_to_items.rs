use laravel::db::Transaction;

/// A photo's EXIF facts, as JSON; null for the other items.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("photo").nullable();
    })
    .await
}
