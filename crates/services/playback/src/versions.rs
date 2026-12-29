//! Several files of one movie or episode: the others point at the primary with `primary_version_id`,

use laravel::prelude::*;

use larafin_db::Item;

/// The item and the versions merged into it, widest first as Jellyfin's `GetAllItemsForMediaSources` orders them.
pub(crate) async fn of(item: &Item) -> laravel::Result<Vec<Item>> {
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
    match source.and_then(larafin_ids::parse_id).filter(|id| *id != item.id) {
        Some(id) => Item::query().with(Item::media).filter(Item::id.eq(id) & Item::primary_version_id.eq(item.id)).first().await?.or_abort(404),
        None => Ok(item),
    }
}

pub fn width(item: &Item) -> i64 {
    item.media_data().into_iter().flat_map(|m| &m.streams).find(|s| s.kind == "Video").and_then(|s| s.width).unwrap_or(0)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ids {
    #[serde(default)]
    pub ids: String,
}
