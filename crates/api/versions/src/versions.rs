//! Several files of one movie or episode: the others point at the primary with `primary_version_id`,
//! stay out of listings, and show as more media sources of the primary.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Item, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_playback::{Ids, width};

/// `POST /videos/merge_versions?ids=`: the widest file becomes the primary, unless one already is.
pub async fn merge(Authenticated(me): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let ids: Vec<Uuid> = larafin_ids::csv_ids(&q.ids);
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
    let item = Item::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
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
    let mut item = larafin_item_query::extras::visible(&user, &id).await?;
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
