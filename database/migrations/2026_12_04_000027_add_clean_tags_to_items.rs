use laravel::db::{AnyTransaction, Driver};

use crate::models::Item;

/// `clean_tags` holds the tags as Jellyfin's `CleanValue` reads them: what blocked and allowed tags are matched against.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("clean_tags").nullable();
    })
    .await?;
    // By distinct tag list, as the people and items migrations do by name.
    let (select, update) = if tx.driver() == Driver::Postgres {
        ("SELECT DISTINCT tags::text AS tags FROM items WHERE tags IS NOT NULL", "UPDATE items SET clean_tags = $1::json WHERE tags::text = $2")
    } else {
        ("SELECT DISTINCT tags FROM items WHERE tags IS NOT NULL", "UPDATE items SET clean_tags = ? WHERE tags = ?")
    };
    for row in tx.query(select).select().await? {
        let tags: String = row.try_get("tags")?;
        let list: Vec<String> = serde_json::from_str(&tags).unwrap_or_default();
        tx.query(update).bind(serde_json::to_string(&Item::clean_tags_of(&list).0)?).bind(tags).statement().await?;
    }
    Ok(())
}
