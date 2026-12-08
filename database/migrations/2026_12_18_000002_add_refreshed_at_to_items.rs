use laravel::db::AnyTransaction;

/// When the item was last refreshed or identified; null leaves it to the automatic refresh interval.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.timestamp("refreshed_at").nullable();
    })
    .await
}
