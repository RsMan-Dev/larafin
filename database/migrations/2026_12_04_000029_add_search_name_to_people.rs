use laravel::db::{AnyTransaction, Driver};

use crate::models::Item;

/// `search_name` is the name a search matches (lowercase, no diacritics), as Jellyfin matches a person's clean name.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("people", |table| {
        table.text("search_name").default("");
    })
    .await?;
    tx.query("UPDATE people SET search_name = lower(name)").statement().await?;
    let update = if tx.driver() == Driver::Postgres { "UPDATE people SET search_name = $1 WHERE name = $2" } else { "UPDATE people SET search_name = ? WHERE name = ?" };
    for row in tx.query("SELECT DISTINCT name FROM people").select().await? {
        let name: String = row.try_get("name")?;
        let key = Item::search_key(&name);
        if key != name.to_lowercase() || key != name.to_ascii_lowercase() {
            tx.query(update).bind(key).bind(name).statement().await?;
        }
    }
    // Without pg_trgm (migration 19) the extension is missing and the index is skipped.
    if tx.driver() == Driver::Postgres && tx.query("SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm'").select_one().await?.is_some() {
        tx.query("CREATE INDEX people_search_name_trigram_index ON people USING gin (search_name gin_trgm_ops)").statement().await?;
    }
    Ok(())
}
