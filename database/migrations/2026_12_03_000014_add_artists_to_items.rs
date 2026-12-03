use laravel::db::AnyTransaction;

/// The artists of a music track or album, as the tags or the folders name them; null for the other kinds.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("artists").nullable();
    })
    .await
}
