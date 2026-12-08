//! What a BoxSet or a playlist holds, and who shares a playlist.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Values, col, values};
use laravel::str::Uuid;
use serde_json::Value;

use super::{DataRow, media_rel};

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct LinkRow {
    ParentId: Uuid,
    ChildId: Uuid,
}

/// Each linked parent's children in order: Jellyfin 12 keeps them in `LinkedChildren`, 10.11 in the item's `Data` JSON.
pub(super) async fn linked(by_path: &HashMap<String, Uuid>) -> laravel::Result<HashMap<Uuid, Vec<Uuid>>> {
    let mut out: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let table = db::table("sqlite_master").connection("jellyfin").filter(col("type").eq("table") & col("name").eq("LinkedChildren")).exists().await?;
    if table {
        let rows: Vec<LinkRow> = db::table("LinkedChildren").connection("jellyfin").select(["ParentId", "ChildId"]).order_by("ParentId").order_by("SortOrder").get().await?;
        for r in rows {
            out.entry(r.ParentId).or_default().push(r.ChildId);
        }
        return Ok(out);
    }
    let parents: Vec<DataRow> = db::table("BaseItems").connection("jellyfin").select(["Id", "Data"]).filter(col("Type").ends_with("Movies.BoxSet") | col("Type").ends_with("Playlists.Playlist")).get().await?;
    for p in parents {
        let data: Value = p.Data.as_deref().and_then(|d| serde_json::from_str(d).ok()).unwrap_or_default();
        let kids = data["LinkedChildren"].as_array().into_iter().flatten().filter_map(|c| {
            c["ItemId"].as_str().and_then(|i| i.parse().ok()).or_else(|| by_path.get(media_rel(c["Path"].as_str()?)?).copied())
        });
        out.entry(p.Id).or_default().extend(kids);
    }
    Ok(out)
}

/// `collection_item` rows: each member once.
pub(super) fn collection_rows(linked: &HashMap<Uuid, Vec<Uuid>>, sets: &HashSet<Uuid>, ids: &HashSet<Uuid>) -> Vec<Values> {
    let mut seen = HashSet::new();
    sets.iter()
        .flat_map(|set| linked.get(set).into_iter().flatten().map(move |item| (*set, *item)))
        .filter(|(set, item)| ids.contains(item) && seen.insert((*set, *item)))
        .map(|(set, item)| values! { collection_id: set, item_id: item })
        .collect()
}

/// `playlist_entries` rows, in Jellyfin's order; an entry gets a new id as Jellyfin 12 keeps none.
pub(super) fn entry_rows(linked: &HashMap<Uuid, Vec<Uuid>>, lists: &HashSet<Uuid>, ids: &HashSet<Uuid>) -> Vec<Values> {
    lists
        .iter()
        .flat_map(|list| linked.get(list).into_iter().flatten().filter(|i| ids.contains(i)).enumerate().map(move |(n, item)| (*list, n, *item)))
        .map(|(list, n, item)| values! { id: laravel::str::uuid(), playlist_id: list, item_id: item, position: n as i32 })
        .collect()
}

/// The owner and the shares of each playlist, from its `Data` JSON.
pub(super) fn user_rows(data: &HashMap<Uuid, Value>, users: &HashSet<Uuid>) -> Vec<Values> {
    let mut rows = Vec::new();
    for (list, d) in data {
        let owner: Option<Uuid> = d["OwnerUserId"].as_str().and_then(|u| u.parse().ok());
        let shares = d["Shares"].as_array().into_iter().flatten().filter_map(|s| Some((s["UserId"].as_str()?.parse::<Uuid>().ok()?, s["CanEdit"].as_bool().unwrap_or(false))));
        for (user, can_edit, is_owner) in owner.map(|o| (o, true, true)).into_iter().chain(shares.map(|(u, e)| (u, e, false))) {
            if users.contains(&user) && (is_owner || Some(user) != owner) {
                rows.push(values! { playlist_id: *list, user_id: user, can_edit: can_edit, is_owner: is_owner });
            }
        }
    }
    rows
}
