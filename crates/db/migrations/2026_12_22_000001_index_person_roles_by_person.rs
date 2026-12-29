use laravel::db::Transaction;

/// Similar looks up the directors or actors of one person's films: the kind filters on the index, not the rows.
/// It starts with person_id, so it replaces the index on person_id alone.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("item_person", |table| {
            table.drop_index(["person_id"]);
            table.index(["person_id", "kind", "item_id"]);
        })
        .await
}
