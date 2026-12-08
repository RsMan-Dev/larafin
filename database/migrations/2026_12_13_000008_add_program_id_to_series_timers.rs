use laravel::db::Transaction;

/// The programme a series timer was made from, kept as Jellyfin keeps it even once that programme has left the guide.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("series_timers", |table| {
            table.uuid("program_id").nullable();
        })
        .await
}
