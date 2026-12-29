use laravel::db::Transaction;

/// Jellyfin's `OriginalLanguage`: the language a film or show was made in, from TMDb, a NFO file or an edit.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.text("original_language").nullable();
    })
    .await
}
