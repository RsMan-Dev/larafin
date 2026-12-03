use laravel::db::AnyTransaction;

/// The user's avatar, stored like an item image entry.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("users", |table| {
        table.json("image").nullable();
    })
    .await
}
