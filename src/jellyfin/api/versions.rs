//! Several files of one movie or episode: the others point at the primary with `primary_version_id`,
//! stay out of listings, and show as more media sources of the primary.

use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::jellyfin::resources;
use crate::models::{Item, User};
use crate::policies::AdminPolicy;

/// The item, then the versions merged into it.
pub async fn of(item: &Item) -> laravel::Result<Vec<Item>> {
    let others = Item::query().filter(Item::primary_version_id.eq(item.id)).order_by(Item::name).get().await?;
    Ok(std::iter::once(item.clone()).chain(others).collect())
}

/// The version a client asked for with `MediaSourceId`, else the item.
pub async fn pick(item: Item, source: Option<&str>) -> laravel::Result<Item> {
    match source.and_then(resources::parse_id).filter(|id| *id != item.id) {
        Some(id) => Item::query().filter(Item::id.eq(id) & Item::primary_version_id.eq(item.id)).first().await?.or_abort(404),
        None => Ok(item),
    }
}

fn width(item: &Item) -> i64 {
    let streams = item.media.as_ref().and_then(|m| m["streams"].as_array().cloned()).unwrap_or_default();
    streams.iter().find(|s| s["type"] == "Video").and_then(|s| s["width"].as_i64()).unwrap_or(0)
}

#[laravel::query]
pub struct Ids {
    ids: String,
}

/// `POST /videos/merge_versions?ids=`: the widest file becomes the primary, unless one already is.
pub async fn merge(Authenticated(me): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let ids: Vec<Uuid> = q.ids.split(',').filter_map(resources::parse_id).collect();
    let items = Item::query().filter(Item::id.is_in(&ids) & Item::kind.is_in(["Movie", "Episode"])).get().await?;
    if items.len() < 2 || items.len() != ids.len() {
        return Err(laravel::abort(400));
    }
    let primary = match primaries(&items).await? {
        Some(id) => id,
        None => items.iter().max_by_key(|i| width(i)).or_abort(400)?.id,
    };
    let others: Vec<Uuid> = items.iter().map(|i| i.id).filter(|id| *id != primary).collect();
    Item::query().filter(Item::id.is_in(&others) | Item::primary_version_id.is_in(&others)).update().primary_version_id(Some(primary)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Among the items, one that already has versions merged into it.
async fn primaries(items: &[Item]) -> laravel::Result<Option<Uuid>> {
    let ids: Vec<Uuid> = items.iter().filter(|i| i.primary_version_id.is_none()).map(|i| i.id).collect();
    let owner = Item::query().filter(Item::primary_version_id.is_in(&ids)).first().await?;
    Ok(owner.and_then(|o| o.primary_version_id))
}

/// `DELETE /videos/{id}/alternate_sources`: every version becomes its own item again.
pub async fn split(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let primary = item.primary_version_id.unwrap_or(item.id);
    Item::query().filter(Item::primary_version_id.eq(primary)).update().primary_version_id(None::<Uuid>).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /videos/{id}/additional_parts`: the stacked files after the first one, as video entries.
/// shortcut: the parts have no Id and no runtime of their own, upgrade when a client needs them.
pub async fn parts(Authenticated(_): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Value>> {
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let paths: Vec<&str> = item.media.as_ref().and_then(|m| m["additional_parts"].as_array()).into_iter().flatten().filter_map(|p| p.as_str()).collect();
    let items: Vec<Value> = paths.iter().map(|p| json!({ "Name": p.rsplit('/').next(), "Path": p, "Type": "Video" })).collect();
    Ok(Json(json!({ "Items": items, "TotalRecordCount": paths.len(), "StartIndex": 0 })))
}
