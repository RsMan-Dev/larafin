use laravel::db::{AnyTransaction, Driver};

/// Jellyfin's `OwnerId` and `ExtraType`: a trailer or bonus video belongs to its movie, episode or series.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.uuid("owner_id").nullable().index();
        table.text("extra_type").nullable();
    })
    .await?;
    // Postgres plans the new owner_id IS NULL filter of every listing badly until the column has statistics.
    if tx.driver() == Driver::Postgres {
        tx.query("ANALYZE items").statement().await?;
    }
    Ok(())
}
