use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use laravel::db::{self, Condition, col};
use laravel::str::Uuid;

use larafin_db::{Item, User};
use larafin_item_query::{ItemQuery, UuidHasher, engine_conditions, engine_driver, keys_without_playlists, readable};
use larafin_item_resources::Shape;

/// The first `n` items of the engine conditions and `extra` in `sorts`, `None` when it can't run them (SQL then).
pub(crate) async fn engine_latest(user: &User, engine: Option<Vec<Condition>>, extra: &[Condition], sorts: Vec<db::Order>, n: usize) -> laravel::Result<Option<Vec<Item>>> {
    if engine_driver() != "embedded" {
        return Ok(None);
    }
    let Some(mut conds) = engine else { return Ok(None) };
    conds.extend(extra.iter().cloned());
    let Some((keys, _)) = engine_keys(user, conds, sorts, 0, n as u64).await? else { return Ok(None) };
    Ok(Some(larafin_item_query::in_key_order(Item::query(), keys).await?))
}

/// The engine's sort columns of a `SortBy` field; `None` for the fields only SQL orders by.
pub(crate) fn engine_sort(field: &str) -> Option<&'static [&'static str]> {
    Some(match field {
        "SortName" | "Name" => &["sort_name"],
        "DateCreated" => &["created_micros"],
        "PremiereDate" => &["year", "premiere_date"],
        "ProductionYear" => &["year"],
        "CommunityRating" => &["community_rating"],
        "CriticRating" => &["critic_rating"],
        "OfficialRating" => &["official_rating"],
        "Runtime" => &["runtime_seconds", "duration_ticks"],
        "IndexNumber" => &["index_number"],
        "ParentIndexNumber" => &["parent_index_number"],
        _ => return None,
    })
}

/// The page of `index` from the embedded engine, when it can filter, order and count the query: the engine returns the
/// keys and the total, and SQL loads the page's rows by key. `None` leaves the query to SQL.
pub(crate) async fn engine_page(user: &User, query: &ItemQuery, shape: &Shape) -> laravel::Result<Option<(Vec<Item>, Vec<usize>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    // Without a limit the whole list comes from the engine, which caps the window at its size.
    let limit = query.limit.unwrap_or(u64::MAX);
    let Some(conds) = engine_conditions(user, query).await? else { return Ok(None) };
    let fields = larafin_media_source::csv(query.sort_by.as_deref().unwrap_or_default());
    let orders = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default());
    let descending = |i: usize| orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
    let mut sorts = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        let Some(columns) = engine_sort(field) else { return Ok(None) };
        sorts.extend(columns.iter().map(|c| if descending(i) { col(*c).desc() } else { col(*c).asc() }));
    }
    sorts.push(if descending(0) { col("sort_name").desc() } else { col("sort_name").asc() });
    let Some((keys, hits_total)) = engine_keys(user, conds, sorts, query.start_index, limit).await? else { return Ok(None) };
    let start = query.start_index as usize;
    let total = if shape.total() { hits_total } else { (start + keys.len()) as u64 };
    let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
    let items = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(keys)), shape, user).get().await?;
    // The rows stay in SQL's order; `order` lists their indices in the engine's order, and the rows it lacks are skipped.
    let mut slots = vec![usize::MAX; rank.len()];
    for (i, item) in items.iter().enumerate() { if let Some(&n) = rank.get(&item.id) { slots[n] = i } }
    let order = slots.into_iter().filter(|&i| i != usize::MAX).collect();
    Ok(Some((items, order, total)))
}

/// The keys of the items passing `conds` that `user` may read, in the order of `sorts`, from `start` for `limit`,
/// with the total: `None` when the engine isn't embedded.
pub(crate) async fn engine_keys(user: &User, conds: Vec<Condition>, sorts: Vec<db::Order>, start: u64, limit: u64) -> laravel::Result<Option<(Vec<Uuid>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    let mut conds = conds;
    // A restricted user's `visible` is added by `keys_without_playlists`, and it already holds the playlists `readable` checks.
    if !larafin_item_query::restricted(user) {
        conds.push(readable(user).await?);
    }
    keys_without_playlists(user, conds, sorts, start, limit).await
}
