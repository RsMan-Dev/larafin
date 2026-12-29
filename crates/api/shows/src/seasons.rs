use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::series::{grouped_series, series_or_404};

/// `GET /Shows/{id}/Seasons`: the series' seasons, specials included, by index.
pub async fn seasons(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(filters): Query<SeasonFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let series = series_or_404(&id, &user).await?;
    let ids = grouped_series(&series, &user).await?;
    let mut seasons = larafin_item_resources::eager_series(Item::query().filter(Item::parent_id.is_in(&ids) & Item::kind.eq("Season")), &shape, &user).get().await?;
    // Like Jellyfin, a season without a number comes last.
    seasons.sort_by_key(|s| (s.index_number.is_none(), s.index_number));
    match filters.is_special_season {
        Some(true) => seasons.retain(|s| s.index_number == Some(0)),
        Some(false) => seasons.retain(|s| s.index_number.is_some_and(|n| n != 0)),
        None => {}
    }
    // Seasons missing from disk are not stored, so only `isMissing=false` keeps any.
    if filters.is_missing == Some(true) {
        seasons.clear();
    }
    // FilterForAdjacency: the season and its neighbours in the listing, none if it is not listed.
    if let Some(at) = filters.adjacent_to {
        seasons = match seasons.iter().position(|s| s.id == at) {
            Some(p) => seasons.drain(p.saturating_sub(1)..(p + 2).min(seasons.len())).collect(),
            None => Vec::new(),
        };
    }
    let total_record_count = seasons.len() as u64;
    let view = larafin_item_resources::view(&mut seasons, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: seasons.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeasonFilters {
    is_special_season: Option<bool>,
    is_missing: Option<bool>,
    adjacent_to: Option<Uuid>,
}
