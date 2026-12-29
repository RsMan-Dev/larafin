//! Several files of one movie or episode: the others point at the primary with `primary_version_id`,
//! stay out of listings, and show as more media sources of the primary.

use crate::jellyfin::api::users::UserChoice;
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use serde::Serialize;

use super::listing::Page;
use crate::jellyfin::resources;
use crate::models::{Item, User};
use crate::policies::AdminPolicy;

/// The item and the versions merged into it, widest first as Jellyfin's `GetAllItemsForMediaSources` orders them.
pub async fn of(item: &Item) -> laravel::Result<Vec<Item>> {
    let others = Item::query().with(Item::media).filter(Item::primary_version_id.eq(item.id)).order_by(Item::name).get().await?;
    let mut all: Vec<Item> = std::iter::once(item.clone()).chain(others).collect();
    all.sort_by_key(|v| (v.id != item.id, std::cmp::Reverse(width(v))));
    Ok(all)
}

/// `of` from the versions already loaded on the item (with their media), without asking the database again.
pub fn loaded(item: &Item) -> Vec<&Item> {
    let mut all: Vec<&Item> = std::iter::once(item).chain(item.versions.try_loaded().into_iter().flatten()).collect();
    all.sort_by_key(|v| (v.id != item.id, std::cmp::Reverse(width(v))));
    all
}

/// The version a client asked for with `MediaSourceId`, else the item.
pub async fn pick(item: Item, source: Option<&str>) -> laravel::Result<Item> {
    match source.and_then(resources::parse_id).filter(|id| *id != item.id) {
        Some(id) => Item::query().with(Item::media).filter(Item::id.eq(id) & Item::primary_version_id.eq(item.id)).first().await?.or_abort(404),
        None => Ok(item),
    }
}

fn width(item: &Item) -> i64 {
    item.media_data().into_iter().flat_map(|m| &m.streams).find(|s| s.kind == "Video").and_then(|s| s.width).unwrap_or(0)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ids {
    #[serde(default)]
    pub ids: String,
}

/// `POST /videos/merge_versions?ids=`: the widest file becomes the primary, unless one already is.
pub async fn merge(Authenticated(me): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let ids: Vec<Uuid> = resources::csv_ids(&q.ids);
    let items = Item::query().with(Item::media).filter(Item::id.is_in(&ids) & Item::kind.is_in(["Movie", "Episode"])).get().await?;
    if items.len() < 2 {
        return Err(laravel::abort(400));
    }
    let primary = match primaries(&items).await? {
        Some(id) => id,
        None => items.iter().min_by_key(|i| std::cmp::Reverse(width(i))).or_abort(400)?.id,
    };
    let others: Vec<Uuid> = items.iter().map(|i| i.id).filter(|id| *id != primary).collect();
    Item::query().filter(Item::id.is_in(&others) | Item::primary_version_id.is_in(&others)).update().primary_version_id(Some(primary)).await?;
    Item::rebuild_languages().await?;
    Ok(NoContent)
}

/// Among the items, one that already has versions merged into it.
async fn primaries(items: &[Item]) -> laravel::Result<Option<Uuid>> {
    let ids: Vec<Uuid> = items.iter().filter(|i| i.primary_version_id.is_none()).map(|i| i.id).collect();
    let owner = Item::query().filter(Item::primary_version_id.is_in(&ids)).first().await?;
    Ok(owner.and_then(|o| o.primary_version_id))
}

/// `DELETE /videos/{id}/alternate_sources`: every version becomes its own item again.
pub async fn split(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    if !matches!(item.kind.as_str(), "Movie" | "Episode") {
        return Err(laravel::abort(404));
    }
    let primary = item.primary_version_id.unwrap_or(item.id);
    Item::query().filter(Item::primary_version_id.eq(primary)).update().primary_version_id(None::<Uuid>).await?;
    Item::rebuild_languages().await?;
    Ok(NoContent)
}

/// `GET /videos/{id}/additional_parts`: the stacked files after the first one, as video entries.
/// shortcut: the parts have no Id and no runtime of their own, upgrade when a client needs them.
pub async fn parts(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Json<Page<Part>>> {
    let user = choice.user(me).await?;
    let mut item = super::extras::visible(&user, &id).await?;
    item.load(Item::media).await?;
    let paths = item.media_data().map_or(&[][..], |m| m.additional_parts.as_slice());
    let items = paths.iter().map(|p| Part { name: p.rsplit('/').next().map(str::to_owned), path: p.clone(), kind: "Video" }).collect();
    Ok(Json(Page { items, total_record_count: paths.len() as u64, start_index: 0, owner_id: None }))
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Part {
    name: Option<String>,
    path: String,
    #[serde(rename = "Type")]
    kind: &'static str,
}
