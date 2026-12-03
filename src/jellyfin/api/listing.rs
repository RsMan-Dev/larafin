use std::collections::{HashMap, HashSet};

use laravel::db::{self, col};
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::resources::ItemResource;
use crate::models::{Item, User, UserItem};

/// Jellyfin's paged list: `{Items, TotalRecordCount, StartIndex}`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Page {
    pub items: Vec<ItemResource>,
    pub total_record_count: u64,
    pub start_index: u64,
}

/// Item resources with the user's data, series, seasons and child counts, in four queries.
pub async fn resources(items: &[Item], user: &User, server_id: &str) -> laravel::Result<Vec<ItemResource>> {
    resources_with(items, user, server_id, |_| false).await
}

/// `resources`, with `CanDelete` decided per item by `can_delete`.
pub async fn resources_with(items: &[Item], user: &User, server_id: &str, can_delete: impl Fn(&Item) -> bool) -> laravel::Result<Vec<ItemResource>> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
    let related_ids: Vec<Uuid> = items.iter().flat_map(|i| [i.series_id, i.parent_id.filter(|_| matches!(i.kind.as_str(), "Episode" | "Audio"))]).flatten().collect();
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
    // The music artists named on the items and their albums, with their ids; one query for the list.
    let names: Vec<String> = items.iter().chain(related.values()).flat_map(|i| i.artists.iter().flat_map(|a| a.iter())).cloned().collect();
    let artists: HashMap<String, Uuid> = if names.is_empty() {
        HashMap::new()
    } else {
        Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.is_in(names)).get().await?.into_iter().map(|a| (a.name, a.id)).collect()
    };
    // The grouped count: the model query has no group_by or aggregate select.
    let counts: HashMap<Uuid, u64> = db::table("items")
        .select(("parent_id", col("*").count().alias("children")))
        .filter(col("parent_id").is_in(&ids))
        .group_by(["parent_id"])
        .get::<ChildCount>()
        .await?
        .into_iter()
        .map(|c| (c.parent_id, c.children as u64))
        .chain(
            db::table("collection_item")
                .select(("collection_id", col("*").count().alias("children")))
                .filter(col("collection_id").is_in(&ids))
                .group_by(["collection_id"])
                .get::<MemberCount>()
                .await?
                .into_iter()
                .map(|c| (c.collection_id, c.children as u64)),
        )
        .collect();
    let episodes = episode_counts(items, user).await?;
    Ok(items
        .iter()
        .map(|item| {
            let children = (!matches!(item.kind.as_str(), "Movie" | "Episode" | "Audio")).then(|| counts.get(&item.id).copied().unwrap_or(0));
            let mut resource = ItemResource::new(item, data.get(&item.id), &related, &artists, children, server_id);
            resource.can_delete = can_delete(item);
            if let Some(&(total, unplayed)) = episodes.get(&item.id) {
                resource.recursive_item_count = Some(total);
                resource.user_data.unplayed_item_count = Some(unplayed);
                resource.user_data.played_percentage = Some(if total == 0 { 0.0 } else { (total - unplayed) as f64 * 100.0 / total as f64 });
            }
            resource
        })
        .collect())
}

/// For each series and season: (episodes, episodes the user has not played), in two queries.
async fn episode_counts(items: &[Item], user: &User) -> laravel::Result<HashMap<Uuid, (u64, u64)>> {
    let folders: Vec<Uuid> = items.iter().filter(|i| matches!(i.kind.as_str(), "Series" | "Season")).map(|i| i.id).collect();
    if folders.is_empty() {
        return Ok(HashMap::new());
    }
    // Three columns into a struct: the model query selects one column or whole rows.
    let episodes = db::table("items")
        .select(["id", "series_id", "parent_id"])
        .filter(col("kind").eq("Episode") & (col("series_id").is_in(&folders) | col("parent_id").is_in(&folders)))
        .get::<Episode>()
        .await?;
    let ids: Vec<Uuid> = episodes.iter().map(|e| e.id).collect();
    let played: HashSet<Uuid> = UserItem::query()
        .filter(UserItem::user_id.eq(user.id) & UserItem::played.eq(true) & UserItem::item_id.is_in(&ids))
        .pluck(UserItem::item_id)
        .await?
        .into_iter()
        .collect();
    let mut out: HashMap<Uuid, (u64, u64)> = folders.iter().map(|id| (*id, (0, 0))).collect();
    for episode in &episodes {
        for folder in [episode.series_id, episode.parent_id].into_iter().flatten() {
            if let Some(count) = out.get_mut(&folder) {
                count.0 += 1;
                count.1 += u64::from(!played.contains(&episode.id));
            }
        }
    }
    Ok(out)
}

#[derive(db::FromRow)]
struct Episode {
    id: Uuid,
    series_id: Option<Uuid>,
    parent_id: Option<Uuid>,
}

#[derive(db::FromRow)]
struct MemberCount {
    collection_id: Uuid,
    children: i64,
}

#[derive(db::FromRow)]
struct ChildCount {
    parent_id: Uuid,
    children: i64,
}
