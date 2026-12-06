use laravel::db::AnyTransaction;

/// Whether a track has lyrics, for lists that do not load the media document.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.boolean("has_lyrics").default(false);
    }).await
}
