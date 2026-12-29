use laravel::db::Transaction;

/// TMDB's alternative and translated titles of a movie or series, as JSON; null when it has none.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("alternative_titles").nullable();
    })
    .await
}
