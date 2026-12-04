use laravel::db::AnyTransaction;

/// How many times a failed recording was started again, as Jellyfin's `TimerInfo.RetryCount`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("timers", |table| {
        table.integer("retry_count").default(0);
    }).await
}
