use laravel::db::AnyTransaction;

/// Jellyfin's `OriginalLanguage`: the language a film or show was made in, from TMDb, a NFO file or an edit.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.text("original_language").nullable();
    })
    .await
}
