use laravel::db::Transaction;

/// The end of the programme a series timer was made from, as Jellyfin keeps it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("series_timers", |table| {
            table.timestamp("end_date").nullable();
        })
        .await
}
