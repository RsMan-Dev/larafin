use laravel::db::{Driver, Transaction};

/// SQLite sorts without an index: people by sort name and id for the search, items by created_at for the home rows,
/// and movies by kind then sort name and year. Each index is ordered as its route reads it, so no temp B-tree is needed.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() == Driver::Sqlite {
        tx.query("CREATE INDEX people_sort_name_id_search_name_index ON people (sort_name, id, search_name)").statement().await?;
        tx.query("CREATE INDEX items_created_at_id_index ON items (created_at, id)").statement().await?;
        tx.query("DROP INDEX IF EXISTS items_kind_sort_name_index").statement().await?;
        tx.query("CREATE INDEX items_kind_sort_name_year_index ON items (kind, sort_name, year)").statement().await?;
    }
    Ok(())
}
