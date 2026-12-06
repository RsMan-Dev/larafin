use laravel::db::AnyTransaction;

/// The genres of an item in the order its metadata lists them, as Jellyfin keeps them.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("genre_item", |table| {
        table.integer("position").default(0);
    }).await
}
