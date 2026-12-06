use laravel::db::AnyTransaction;

/// Jellyfin's `RemoteTrailers` of a movie or series, as JSON; null when it has none.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("remote_trailers").nullable();
    })
    .await
}
