//! Our locks written back as Jellyfin's `IsLocked` and `BaseItemMetadataFields`: the inverse of the import's reading.

use std::collections::HashMap;

use laravel::db::{self, col, values};
use laravel::str::Uuid;

use crate::models::Item;

/// Replaces the locks of our items in `items` (Jellyfin's ids by our `Uuid`), in batches of 500; a column or table Jellyfin lacks is skipped.
pub(super) async fn write(items: &HashMap<Uuid, String>) -> laravel::Result<u64> {
    let jellyfin = db::connection("jellyfin")?;
    let (has_lock, has_fields) = (jellyfin.schema().has_column("BaseItems", "IsLocked").await?, jellyfin.schema().has_table("BaseItemMetadataFields").await?);
    let table = |name: &str| db::table(name).connection("jellyfin");
    let ids: Vec<Uuid> = items.keys().copied().collect();
    let mut count = 0;
    for batch in ids.chunks(500) {
        let ours = Item::query().filter(Item::id.is_in(batch.to_vec())).get().await?;
        let texts = |locked: bool| -> Vec<String> { ours.iter().filter(|i| i.lock_data == locked).filter_map(|i| items.get(&i.id).cloned()).collect() };
        if has_lock {
            let (locked, free) = (texts(true), texts(false));
            if !locked.is_empty() {
                table("BaseItems").filter(col("Id").is_in(locked)).update(values! { IsLocked: true }).await?;
            }
            if !free.is_empty() {
                table("BaseItems").filter(col("Id").is_in(free)).update(values! { IsLocked: false }).await?;
            }
        }
        if has_fields {
            let all: Vec<String> = ours.iter().filter_map(|i| items.get(&i.id).cloned()).collect();
            table("BaseItemMetadataFields").filter(col("ItemId").is_in(all)).delete().await?;
            for item in &ours {
                let Some(text) = items.get(&item.id) else { continue };
                for name in item.locked_fields.iter().flat_map(|f| f.iter()) {
                    if let Some(field) = Item::LOCKABLE.iter().position(|n| n == name) {
                        table("BaseItemMetadataFields").insert(values! { Id: field as i64, ItemId: text.as_str() }).await?;
                    }
                }
            }
        }
        count += ours.len() as u64;
    }
    Ok(count)
}
