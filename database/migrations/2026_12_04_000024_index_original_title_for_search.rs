use laravel::db::{AnyTransaction, Driver};

/// A search matches `search_name` OR `original_title`: without the second column in an index, every search reads the whole table.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        Driver::MySql | Driver::MariaDb => {}
        Driver::Sqlite => {
            tx.query("DROP INDEX IF EXISTS items_id_search_name_index").statement().await?;
            tx.query("CREATE INDEX items_id_search_name_index ON items (id, search_name, original_title)").statement().await?;
        }
        Driver::Postgres => {
            if tx.query("SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm'").select_one().await?.is_some() {
                tx.query("CREATE INDEX items_original_title_trigram_index ON items USING gin (original_title gin_trgm_ops)").statement().await?;
            }
        }
    }
    Ok(())
}
