use laravel::db::{Driver, Transaction};

/// Commits stop waiting for the journal flush; a power cut loses under a second of writes, never corrupts data.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        // ALTER DATABASE applies to new connections only, which is what we want: migrate runs before serve.
        Driver::Postgres => {
            tx.query("DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET synchronous_commit = off', current_database()); END $$").statement().await?;
        }
        Driver::MySql | Driver::MariaDb | Driver::Sqlite => {}
    }
    Ok(())
}
