use laravel::db::AnyTransaction;

/// The programme a series timer was made from, kept as Jellyfin keeps it even once that programme has left the guide.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("series_timers", |table| {
            table.uuid("program_id").nullable();
        })
        .await
}
