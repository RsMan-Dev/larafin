use laravel::db::{AnyTransaction, Driver};

/// A search orders its LIKE matches by key: SQLite read every wide row (5 ms); (id, name) answers from the index (0.6 ms).
/// Postgres searches through the trigram index instead. Listing every visible item by sort name sorted the whole table:
/// walking a partial index takes 3.5 ms down to 0.1 ms.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        // TEXT columns take no plain index there.
        Driver::MySql | Driver::MariaDb => return Ok(()),
        Driver::Sqlite => {
            tx.query("CREATE INDEX items_id_name_index ON items (id, name)").statement().await?;
        }
        Driver::Postgres => {}
    }
    tx.query("CREATE INDEX items_sort_name_visible_index ON items (sort_name, kind, open_access, id) WHERE primary_version_id IS NULL")
        .statement()
        .await?;
    Ok(())
}
