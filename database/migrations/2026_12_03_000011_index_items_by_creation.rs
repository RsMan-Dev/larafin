use laravel::db::AnyTransaction;

/// Latest walks primary items newest first, straight from the index, with or without planner statistics.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.index(["primary_version_id", "created_at"]);
    })
    .await
}
