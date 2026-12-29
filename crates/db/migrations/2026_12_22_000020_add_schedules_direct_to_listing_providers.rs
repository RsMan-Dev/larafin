use laravel::db::Transaction;

/// SchedulesDirect's account and lineup, which its login and lineup requests take.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("listing_providers", |table| {
        table.text("username").nullable();
        table.text("listings_id").nullable();
        table.text("zip_code").nullable();
        table.text("country").nullable();
    })
    .await
}
