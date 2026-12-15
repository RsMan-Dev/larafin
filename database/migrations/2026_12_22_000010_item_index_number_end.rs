use laravel::db::Transaction;

/// The last episode of a file that holds several (`S01E01-E02`), kept beside `index_number` as Jellyfin's IndexNumberEnd.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("index_number_end").nullable();
    }).await?;
    Ok(())
}
