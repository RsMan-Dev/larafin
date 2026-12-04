use laravel::db::{AnyTransaction, Driver};

/// `sort_name` is the name /Persons sorts and bounds by: Jellyfin 12.4's SQL `lower()`, which folds ASCII only.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("people", |table| {
        table.text("sort_name").default("").index();
    })
    .await?;
    tx.query("UPDATE people SET sort_name = lower(name)").statement().await?;
    // Postgres lower() folds every script: put back the names whose letters are not all ASCII.
    let update = if tx.driver() == Driver::Postgres { "UPDATE people SET sort_name = $1 WHERE name = $2" } else { "UPDATE people SET sort_name = ? WHERE name = ?" };
    for row in tx.query("SELECT DISTINCT name FROM people").select().await? {
        let name: String = row.try_get("name")?;
        if !name.is_ascii() {
            tx.query(update).bind(name.to_ascii_lowercase()).bind(name).statement().await?;
        }
    }
    Ok(())
}
