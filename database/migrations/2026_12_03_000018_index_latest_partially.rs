use laravel::db::{AnyTransaction, Driver};

/// Postgres can't walk (primary_version_id, created_at) in date order under `IS NULL` and sorted the whole table for Latest;
/// SQLite walks the composite index but picks a worse plan with the partial one, so it keeps it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Postgres {
        return Ok(());
    }
    tx.schema().alter("items", |table| {
        table.drop_index(["primary_version_id", "created_at"]);
    })
    .await?;
    tx.query("CREATE INDEX items_latest_index ON items (created_at) WHERE primary_version_id IS NULL").statement().await?;
    Ok(())
}
