use laravel::db::Transaction;

/// Whether a track has lyrics, for lists that do not load the media document.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.boolean("has_lyrics").default(false);
    }).await
}
