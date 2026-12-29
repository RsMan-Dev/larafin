use laravel::db::Transaction;

/// Jellyfin's `DisplayOrder` of a series (`Aired`, `Absolute`, `DVD`), kept as sent.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.string("display_order").nullable();
    }).await?;
    Ok(())
}
