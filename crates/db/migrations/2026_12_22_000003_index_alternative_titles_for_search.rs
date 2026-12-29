use laravel::db::{Transaction, Driver};

/// A search also matches the alternative titles: one OR'd column without an index makes Postgres drop the other
/// trigram indexes and read the whole table (0.1 ms to 5 ms a search).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() == Driver::Sqlite {
        tx.query("DROP INDEX IF EXISTS items_id_search_name_index").statement().await?;
        tx.query("CREATE INDEX items_id_search_name_index ON items (id, search_name, original_title, sort_name, alternative_titles)").statement().await?;
    }
    if tx.driver() == Driver::Postgres && tx.query("SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm'").select_one().await?.is_some() {
        tx.query("CREATE INDEX items_alternative_titles_trigram_index ON items USING gin ((alternative_titles::text) gin_trgm_ops)").statement().await?;
    }
    Ok(())
}
