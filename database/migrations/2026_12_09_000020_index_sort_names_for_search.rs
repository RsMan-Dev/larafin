use laravel::db::{AnyTransaction, Driver};

/// A search also matches the sort name (12.4's provider): without it in an index (trigram, or covering on SQLite), every
/// search reads the whole table.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.driver() == Driver::Sqlite {
        tx.query("DROP INDEX IF EXISTS items_id_search_name_index").statement().await?;
        tx.query("CREATE INDEX items_id_search_name_index ON items (id, search_name, original_title, sort_name)").statement().await?;
    }
    if tx.driver() == Driver::Postgres && tx.query("SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm'").select_one().await?.is_some() {
        tx.query("CREATE INDEX items_sort_name_trigram_index ON items USING gin (sort_name gin_trgm_ops)").statement().await?;
        tx.query("CREATE INDEX people_sort_name_trigram_index ON people USING gin (sort_name gin_trgm_ops)").statement().await?;
    }
    Ok(())
}
