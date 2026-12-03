use laravel::db::{AnyTransaction, Driver};

/// Almost every item has no primary version: with planner statistics a full index looks useless and SQLite scans the table.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.drop_index(["primary_version_id"]);
    })
    .await?;
    let sql = match tx.driver() {
        Driver::Postgres | Driver::Sqlite => "CREATE INDEX items_primary_version_id_index ON items (primary_version_id) WHERE primary_version_id IS NOT NULL",
        Driver::MySql | Driver::MariaDb => "CREATE INDEX items_primary_version_id_index ON items (primary_version_id)",
    };
    tx.query(sql).statement().await?;
    Ok(())
}
