use laravel::db::AnyTransaction;

/// Jellyfin's `IsLocked` and `LockedFields`: a locked item, or a locked field, keeps its metadata from the providers.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.boolean("lock_data").default(false);
        table.json("locked_fields").nullable();
    })
    .await
}
