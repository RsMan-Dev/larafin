use laravel::db::Transaction;

/// How many times a failed recording was started again, as Jellyfin's `TimerInfo.RetryCount`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("timers", |table| {
        table.integer("retry_count").default(0);
    }).await
}
