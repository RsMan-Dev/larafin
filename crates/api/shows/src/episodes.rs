use std::collections::HashMap;

use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::aired_order::aired_order;
use crate::series::{grouped_series, series_or_404};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeFilters {
    season_id: Option<Uuid>,
    season: Option<i32>,
    is_missing: Option<bool>,
    sort_by: Option<String>,
    adjacent_to: Option<Uuid>,
    start_item_id: Option<Uuid>,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
}

/// A random sort key: a shuffle of the listing, with no order to keep.
fn random_key() -> u64 {
    let mut bytes = [0u8; 8];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).expect("the system has randomness");
    u64::from_le_bytes(bytes)
}

/// `GET /Shows/{id}/Episodes`: optionally one season by id or by number, paged.
pub async fn episodes(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(filters): Query<EpisodeFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let series = series_or_404(&id, &user).await?;
    let ids = grouped_series(&series, &user).await?;
    // Like the controller: `seasonId` wins, `season` is the first season with that number, an unknown one has no episodes.
    let seasons = Item::query().filter(Item::parent_id.is_in(&ids) & Item::kind.eq("Season")).order_by(Item::sort_name).order_by(Item::id);
    let season = match (filters.season_id, filters.season) {
        (Some(id), _) => match seasons.filter(Item::id.eq(id)).first().await? {
            Some(season) => Some(Some(season)),
            None => return Err(laravel::abort(404)),
        },
        (None, Some(n)) => Some(seasons.filter(Item::index_number.eq(n)).first().await?),
        (None, None) => None,
    };
    let base = Item::query().filter(Item::series_id.is_in(&ids) & Item::kind.eq("Episode"));
    // A numbered season with DisplaySpecialsWithinSeasons lists its aired episodes, specials among them, sorted in memory.
    let aired = match &season {
        Some(Some(season)) if season.index_number.is_some_and(|n| n != 0) && display_specials_within_seasons() => season.index_number,
        _ => None,
    };
    // `episode_order` keeps the listing: one season's episodes (unnumbered ones belong to the unnumbered season), else the series'.
    let query = match (season, aired) {
        (None, _) => base.filter(!Item::listing_position.is_null()).order_by(Item::listing_position),
        (Some(None), _) => base.filter(Item::id.is_in(Vec::<Uuid>::new())),
        (Some(Some(_)), Some(n)) => base.filter(Item::airs_after_season.eq(n) | (Item::airs_after_season.is_null() & (Item::airs_before_season.eq(n) | (Item::airs_before_season.is_null() & Item::parent_index_number.eq(n))))),
        (Some(Some(season)), None) => {
            let number = match season.index_number {
                Some(n) => Item::parent_index_number.eq(n),
                None => Item::parent_index_number.is_null(),
            };
            let query = base.filter(Item::parent_id.eq(season.id) | number);
            // Season 0 sorts by name, the others in aired order.
            if season.index_number == Some(0) { query.order_by(Item::sort_name).order_by(Item::id) } else { query.order_by(Item::aired_position) }
        }
    };
    let mut ids: Vec<Uuid> = if aired.is_some() {
        let mut listed = query.get().await?;
        listed.sort_by(aired_order);
        listed.iter().map(|e| e.id).collect()
    } else {
        query.pluck(Item::id).await?
    };
    // Episodes missing from disk are not stored, so only `isMissing=false` keeps any.
    if filters.is_missing == Some(true) {
        ids.clear();
    }
    // FilterForAdjacency, the controller's last filter: the episode and its neighbours, none if it is not listed.
    if let Some(at) = filters.adjacent_to {
        ids = ids.iter().position(|&id| id == at).map_or(Vec::new(), |p| ids[p.saturating_sub(1)..(p + 2).min(ids.len())].to_vec());
    }
    // `startItemId`: the list from that episode on (inclusive), before the paging; an unlisted one changes nothing.
    if let Some(p) = filters.start_item_id.and_then(|from| ids.iter().position(|&id| id == from)) {
        ids = ids[p..].to_vec();
    }
    if filters.sort_by.as_deref() == Some("Random") {
        ids.sort_by_cached_key(|_| random_key());
    }
    let start = filters.start_index;
    let total = ids.len() as u64;
    let page: Vec<Uuid> = ids.into_iter().skip(start as usize).take(filters.limit.map_or(usize::MAX, |l| l as usize)).collect();
    let total_record_count = if shape.total() { total } else { start + page.len() as u64 };
    // Sorted in place by their place in the page: a map of the models would copy a long list again.
    let place: HashMap<Uuid, usize> = page.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut episodes = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&page)), &shape, &user).get().await?;
    episodes.sort_by_key(|e| place[&e.id]);
    let view = larafin_item_resources::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes.into_iter().map(ItemResource).collect(), total_record_count, start_index: start, owner_id: None }))
}

/// DisplaySpecialsWithinSeasons from the system settings, true until they are saved.
fn display_specials_within_seasons() -> bool {
    larafin_preferences::saved("system")["DisplaySpecialsWithinSeasons"].as_bool().unwrap_or(true)
}
