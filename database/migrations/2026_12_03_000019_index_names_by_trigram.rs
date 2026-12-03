use laravel::db::{AnyTransaction, Driver};

/// Enables pg_trgm when this role may, so search's `name ILIKE '%term%'` uses an index; a refused
/// CREATE EXTENSION would abort the whole migration, hence the check first.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Postgres {
        return Ok(());
    }
    let allowed = "SELECT 1 FROM pg_available_extension_versions WHERE name = 'pg_trgm' AND (installed \
        OR (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) \
        OR (trusted AND has_database_privilege(current_database(), 'CREATE'))) LIMIT 1";
    if tx.query(allowed).select_one().await?.is_none() {
        return Ok(());
    }
    tx.query("CREATE EXTENSION IF NOT EXISTS pg_trgm").statement().await?;
    tx.query("CREATE INDEX items_name_trigram_index ON items USING gin (name gin_trgm_ops)").statement().await?;
    Ok(())
}
