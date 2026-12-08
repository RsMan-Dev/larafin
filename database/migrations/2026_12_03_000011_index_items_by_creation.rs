use laravel::db::Transaction;

/// Latest walks primary items newest first, straight from the index, with or without planner statistics.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.index(["primary_version_id", "created_at"]);
    })
    .await
}
