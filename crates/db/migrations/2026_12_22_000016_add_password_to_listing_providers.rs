use laravel::db::Transaction;

/// The guide's password, kept encrypted as the model's `Encrypted` field reads it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("listing_providers", |table| {
        table.text("password").nullable();
    })
    .await
}
