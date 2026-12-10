use laravel::db::{Driver, Transaction};

/// Similar narrows the candidates by their tags and studios with `?|`, which a GIN index answers; SQLite reads the rows anyway.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        Driver::Postgres => {
            tx.query("CREATE INDEX items_tags_gin_index ON items USING gin (tags)").statement().await?;
            tx.query("CREATE INDEX items_studios_gin_index ON items USING gin ((studios::jsonb))").statement().await?;
        }
        Driver::MySql | Driver::MariaDb | Driver::Sqlite => {}
    }
    Ok(())
}
