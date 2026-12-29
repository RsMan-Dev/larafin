use laravel::db::Transaction;

/// A person's biography (Jellyfin's Overview) and when TMDB last refreshed them; null until refreshed.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("people", |table| {
        table.text("overview").nullable();
        table.timestamp("date_last_refreshed").nullable();
    })
    .await
}
