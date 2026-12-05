use laravel::db::{AnyTransaction, Driver};

use crate::models::Item;

/// `search_name` follows Jellyfin 12.4's clean name: punctuation becomes a space, spaces collapse.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let tables = [
        ("SELECT DISTINCT name, search_name FROM items", "UPDATE items SET search_name = $1 WHERE name = $2", "UPDATE items SET search_name = ? WHERE name = ?"),
        ("SELECT DISTINCT name, search_name FROM people", "UPDATE people SET search_name = $1 WHERE name = $2", "UPDATE people SET search_name = ? WHERE name = ?"),
    ];
    for (select, postgres, sqlite) in tables {
        let update = if tx.driver() == Driver::Postgres { postgres } else { sqlite };
        for row in tx.query(select).select().await? {
            let (name, old): (String, String) = (row.try_get("name")?, row.try_get("search_name")?);
            let key = Item::search_key(&name);
            if key != old {
                tx.query(update).bind(key).bind(name).statement().await?;
            }
        }
    }
    Ok(())
}
