use std::collections::HashMap;

use laravel::db::{self, col};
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

/// Item resources with the user's data, series, seasons and child counts, in four queries.
pub async fn resources(items: &[Item], user: &User, server_id: &str) -> laravel::Result<Vec<Value>> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
    let related_ids: Vec<Uuid> = items.iter().flat_map(|i| [i.series_id, i.parent_id.filter(|_| i.kind == "Episode")]).flatten().collect();
    let data: HashMap<Uuid, UserItem> = UserItem::query()
        .filter(UserItem::user_id.eq(user.id) & UserItem::item_id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|d| (d.item_id, d))
        .collect();
    let related: HashMap<Uuid, Item> = if related_ids.is_empty() {
        HashMap::new()
    } else {
        Item::query().filter(Item::id.is_in(&related_ids)).get().await?.into_iter().map(|s| (s.id, s)).collect()
    };
    let counts: HashMap<Uuid, u64> = db::table("items")
        .select(("parent_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_in(&ids))
        .group_by(["parent_id"])
        .get::<ChildCount>()
        .await?
        .into_iter()
        .map(|c| (c.parent_id, c.children as u64))
        .collect();
    Ok(items
        .iter()
        .map(|item| {
            let children = (!matches!(item.kind.as_str(), "Movie" | "Episode")).then(|| counts.get(&item.id).copied().unwrap_or(0));
            serde_json::to_value(ItemResource::new(item, data.get(&item.id), &related, children, server_id)).unwrap_or_default()
        })
        .collect())
}

#[derive(db::FromRow)]
struct ChildCount {
    parent_id: Uuid,
    children: i64,
}
