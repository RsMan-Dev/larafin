use laravel::db::AnyTransaction;

/// The priority and keep rule of timers, and the time, episode and start rules of series timers, as Jellyfin keeps them.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("timers", |table| {
            table.integer("priority").default(0);
            table.string("keep_until").default("UntilDeleted");
        })
        .await?;
    tx.schema()
        .alter("series_timers", |table| {
            table.boolean("record_any_time").default(true);
            table.boolean("skip_episodes_in_library").default(false);
            table.string("keep_until").default("UntilDeleted");
            table.integer("priority").default(0);
            table.timestamp("start_date").nullable();
        })
        .await
}
