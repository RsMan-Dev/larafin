use laravel::db::Transaction;

/// An item page reads its cast, genres and collections by item.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for pivot in ["item_person", "genre_item", "collection_item"] {
        tx.schema().alter(pivot, |table| {
            table.index(["item_id"]);
        })
        .await?;
    }
    Ok(())
}
