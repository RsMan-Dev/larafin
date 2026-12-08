use laravel::db::AnyTransaction;

/// The album a music video is in, from its NFO or its tags; null for every other item.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.text("album").nullable();
    })
    .await
}
