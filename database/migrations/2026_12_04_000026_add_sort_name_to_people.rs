use laravel::db::{AnyTransaction, Driver};

/// `sort_name` is the name /Persons sorts and bounds by: Jellyfin 12.4's SQL `lower()`, which folds ASCII only.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("people", |table| {
        table.text("sort_name").default("").index();
    })
    .await?;
    let update = if tx.driver() == Driver::Postgres { "UPDATE people SET sort_name = $1 WHERE id = $2" } else { "UPDATE people SET sort_name = ? WHERE id = ?" };
    for row in tx.query("SELECT id, name FROM people").select().await? {
        let (id, name): (String, String) = (row.try_get("id")?, row.try_get("name")?);
        tx.query(update).bind(name.to_ascii_lowercase()).bind(id).statement().await?;
    }
    Ok(())
}
