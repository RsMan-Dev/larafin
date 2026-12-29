use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::next_up::NextUpFilters;

/// `GET /Shows/Upcoming`: episodes airing after today, soonest first.
pub async fn upcoming(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // Jellyfin keeps the episodes premiering from yesterday on, under the parent recursively, and pages them without a default limit.
    let since = laravel::time::today().minus(1.days());
    let mut conds = vec![Item::kind.eq("Episode") & Item::premiere_date.ge(since)];
    if let Some(parent) = filters.parent_id {
        conds.push(Item::parent_id.eq(parent) | Item::series_id.eq(parent));
    }
    let limit = filters.limit.unwrap_or(u64::MAX);
    let start = filters.start_index;
    let query = conds.iter().cloned().fold(Item::query(), |q, c| q.filter(c)).filter(larafin_item_query::api_access::visible(&user).await?);
    let mut episodes = match larafin_item_query::keys_without_playlists(&user, conds, vec![laravel::db::col("premiere_date").asc(), laravel::db::col("sort_name").asc()], start, limit).await? {
        Some((keys, _)) => larafin_item_query::in_key_order(larafin_item_resources::eager(Item::query(), &shape, &user), keys).await?,
        None => {
            let found = larafin_item_resources::eager(query.order_by(Item::premiere_date).offset(start), &shape, &user);
            match filters.limit { Some(limit) => found.limit(limit), None => found }.get().await?
        }
    };
    let total_record_count = episodes.len() as u64;
    let view = larafin_item_resources::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes.into_iter().map(ItemResource).collect(), total_record_count, start_index: start, owner_id: None }))
}
