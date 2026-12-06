use laravel::db::AnyTransaction;

/// The end of the programme a series timer was made from, as Jellyfin keeps it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("series_timers", |table| {
            table.timestamp("end_date").nullable();
        })
        .await
}
