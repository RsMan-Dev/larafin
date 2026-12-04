use laravel::db::{AnyTransaction, Driver};

use crate::models::Item;

/// `search_name` is the name a search matches (lowercase, no diacritics); the indexes of `name` move to it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.text("search_name").default("");
    })
    .await?;
    tx.query("UPDATE items SET search_name = lower(name)").statement().await?;
    // lower() leaves the other scripts alone on SQLite: fold the names it did not reduce, by distinct name.
    let update = if tx.driver() == Driver::Postgres { "UPDATE items SET search_name = $1 WHERE name = $2" } else { "UPDATE items SET search_name = ? WHERE name = ?" };
    for row in tx.query("SELECT DISTINCT name FROM items").select().await? {
        let name: String = row.try_get("name")?;
        let key = Item::search_key(&name);
        if key != name.to_lowercase() || key != name.to_ascii_lowercase() {
            tx.query(update).bind(key).bind(name).statement().await?;
        }
    }
    match tx.driver() {
        Driver::MySql | Driver::MariaDb => {}
        Driver::Sqlite => {
            tx.query("DROP INDEX IF EXISTS items_id_name_index").statement().await?;
            tx.query("CREATE INDEX items_id_search_name_index ON items (id, search_name)").statement().await?;
        }
        Driver::Postgres => {
            tx.query("DROP INDEX IF EXISTS items_name_trigram_index").statement().await?;
            // Without pg_trgm (migration 19) the extension is missing and the index is skipped.
            if tx.query("SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm'").select_one().await?.is_some() {
                tx.query("CREATE INDEX items_search_name_trigram_index ON items USING gin (search_name gin_trgm_ops)").statement().await?;
            }
        }
    }
    Ok(())
}
