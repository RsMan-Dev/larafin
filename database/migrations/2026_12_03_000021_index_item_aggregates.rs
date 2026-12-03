use laravel::db::{AnyTransaction, Driver};

/// Years, ratings and studios are listed as distinct values of the visible items: SQLite and Postgres read every wide row.
/// Covering the visibility columns lets them read the index alone: 4 ms down to 0.1-0.5 ms on SQLite, 3 ms to 0.4 ms on Postgres.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        // TEXT and JSON columns take no plain index there.
        Driver::MySql | Driver::MariaDb => return tx.schema().alter("items", |table| {
            table.index(["year", "kind", "open_access", "id"]);
        }).await,
        // `json` has no equality: Postgres refused `SELECT DISTINCT studios` (500 on /Studios) and an index on it.
        Driver::Postgres => {
            tx.query("ALTER TABLE items ALTER COLUMN studios TYPE jsonb USING studios::jsonb").statement().await?;
        }
        Driver::Sqlite => {}
    }
    for sql in [
        "CREATE INDEX items_year_visible_index ON items (year, kind, open_access, id) WHERE primary_version_id IS NULL",
        "CREATE INDEX items_official_rating_visible_index ON items (official_rating, kind, open_access, id) WHERE primary_version_id IS NULL",
        "CREATE INDEX items_studios_visible_index ON items (studios, kind, open_access, id) WHERE primary_version_id IS NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
