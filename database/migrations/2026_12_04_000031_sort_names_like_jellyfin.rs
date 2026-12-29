use laravel::db::{Transaction, Driver};

const SQLITE: &str = "UPDATE items SET sort_name = ? WHERE kind = ? AND name = ? AND sort_name = ? AND coalesce(parent_index_number, -1) = ? AND coalesce(index_number, -1) = ?";
const POSTGRES: &str = "UPDATE items SET sort_name = $1 WHERE kind = $2 AND name = $3 AND sort_name = $4 AND coalesce(parent_index_number, -1) = $5 AND coalesce(index_number, -1) = $6";

/// Sort names written as the lowercase name get Jellyfin's `GetSortName`; imported and forced ones differ from it and stay.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let rules = crate::models::current_sort_rules().await?;
    let update = if tx.driver() == Driver::Postgres { POSTGRES } else { SQLITE };
    let rows = tx.query("SELECT DISTINCT kind, name, sort_name, parent_index_number, index_number FROM items").select().await?;
    for row in rows {
        let (name, sort_name): (String, String) = (row.try_get("name")?, row.try_get("sort_name")?);
        if sort_name != name.to_lowercase() {
            continue;
        }
        let kind: String = row.try_get("kind")?;
        let (season, number): (Option<i32>, Option<i32>) = (row.try_get("parent_index_number")?, row.try_get("index_number")?);
        let key = rules.key_of(&kind, &name, season, number);
        if key != sort_name {
            tx.query(update).bind(key).bind(kind).bind(name).bind(sort_name).bind(season.unwrap_or(-1)).bind(number.unwrap_or(-1)).statement().await?;
        }
    }
    Ok(())
}
