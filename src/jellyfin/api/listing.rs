use std::collections::HashMap;

use laravel::str::Uuid;
use serde::Serialize;
use serde_json::Value;

use crate::jellyfin::resources::ItemResource;
use crate::models::{Item, User, UserItem};

/// Jellyfin's paged list: `{Items, TotalRecordCount, StartIndex}`.
#[derive(Serialize)]
pub struct Page {
    pub items: Vec<Value>,
    pub total_record_count: u64,
    pub start_index: u64,
}

/// Item resources with the user's data and series, loaded in two queries.
pub async fn resources(items: &[Item], user: &User, server_id: &str) -> laravel::Result<Vec<Value>> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
    let series_ids: Vec<Uuid> = items.iter().filter_map(|i| i.series_id).collect();
    let data: HashMap<Uuid, UserItem> = UserItem::query()
        .filter(UserItem::user_id.eq(user.id) & UserItem::item_id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|d| (d.item_id, d))
        .collect();
    let series: HashMap<Uuid, Item> = if series_ids.is_empty() {
        HashMap::new()
    } else {
        Item::query().filter(Item::id.is_in(&series_ids)).get().await?.into_iter().map(|s| (s.id, s)).collect()
    };
    Ok(items
        .iter()
        .map(|item| {
            let series = item.series_id.and_then(|id| series.get(&id));
            serde_json::to_value(ItemResource::new(item, data.get(&item.id), series, server_id)).unwrap_or_default()
        })
        .collect())
}
