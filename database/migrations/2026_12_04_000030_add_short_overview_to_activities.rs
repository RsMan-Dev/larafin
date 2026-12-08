use laravel::db::Transaction;

/// Jellyfin's second line of an entry: the address of a sign-in, absent from most kinds.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("activities", |table| {
        table.text("short_overview").nullable();
    })
    .await
}
