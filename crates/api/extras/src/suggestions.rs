use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_item_query::ItemQuery;
use larafin_item_query::conditions;
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// What `GET /items/suggestions` reads: Jellyfin's `mediaType` and `type` filters, a window and whether to count.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionQuery {
    media_type: Option<String>,
    r#type: Option<String>,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
    #[serde(default)]
    enable_total_record_count: bool,
}

/// `GET /items/suggestions`: items of any kind the filters allow, played or not, at random, as `SuggestionsController`.
pub async fn suggestions(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<SuggestionQuery>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let filters = ItemQuery::of_kinds(query.r#type.clone().filter(|t| !t.is_empty()), query.media_type.clone());
    let matching = conditions(&user, &filters).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = matching.clone();
    let start_index = query.start_index;
    let random = larafin_item_resources::eager(matching.order_by(laravel::db::random()).offset(start_index), &Shape::full_with_sources(), &user);
    let mut items = match query.limit {
        Some(limit) => random.limit(limit),
        None => random,
    }
    .get()
    .await?;
    let total_record_count = if query.enable_total_record_count { larafin_item_resources::total(&counted, start_index, query.limit, items.len()).await? } else { start_index + items.len() as u64 };
    let view = larafin_item_resources::view(&mut items, &user, server_id(), Shape::full_with_sources()).await?;
    Ok(Scoped(view, Page { items: items.into_iter().map(ItemResource).collect(), total_record_count, start_index, owner_id: None }))
}
