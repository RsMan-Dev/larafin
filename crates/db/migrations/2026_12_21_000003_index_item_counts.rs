use laravel::db::Transaction;

/// The child, season and episode counts filter items by parent or series, and by kind: these indexes serve them, and
/// the single-column ones on parent_id and series_id are their prefixes.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.index(["parent_id", "kind"]);
        table.index(["series_id", "kind"]);
        table.drop_index(["parent_id"]);
        table.drop_index(["series_id"]);
    })
    .await
}
