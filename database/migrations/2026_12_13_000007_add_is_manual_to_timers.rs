use laravel::db::Transaction;

/// Whether a user cancelled the timer of a series episode, as Jellyfin's `TimerInfo.IsManual`: a rule change never books it again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("timers", |table| {
        table.boolean("is_manual").default(false);
    }).await
}
