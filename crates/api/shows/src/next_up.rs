use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_defaults::defaults;
use larafin_accounts::UserChoice;
use larafin_db::{Item, SeriesProgress, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NextUpFilters {
    series_id: Option<Uuid>,
    pub(crate) limit: Option<u64>,
    pub(crate) parent_id: Option<Uuid>,
    next_up_date_cutoff: Option<String>,
    #[serde(default)]
    pub(crate) start_index: u64,
    #[serde(default = "defaults::yes")]
    enable_total_record_count: bool,
    #[serde(default = "defaults::yes")]
    enable_resumable: bool,
    #[serde(default)]
    enable_rewatching: bool,
}

/// `GET /Shows/NextUp`: per show whose last episode was finished, the next unplayed one, most recent first.
pub async fn next_up(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(filters): Query<NextUpFilters>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // Kotlin sends a zoneless `LocalDateTime`, read as UTC like Jellyfin's server clock.
    let cutoff: Option<Timestamp> = filters.next_up_date_cutoff.as_deref().map(|t| t.parse().or_else(|_| format!("{t}Z").parse())).transpose().map_err(|_| laravel::abort(400))?;
    let mut cursors = SeriesProgress::query().filter(SeriesProgress::user_id.eq(user.id) & SeriesProgress::up_next.eq(true));
    if let Some(series) = filters.series_id {
        cursors = cursors.filter(SeriesProgress::series_id.eq(series));
    }
    if let Some(at) = cutoff {
        cursors = cursors.filter(SeriesProgress::last_played_at.ge(at));
    }
    // Like Jellyfin, `enableResumable=false` drops a show whose next episode was begun (the client lists it under Resume).
    if !filters.enable_resumable {
        cursors = cursors.filter(SeriesProgress::position_ms.eq(0));
    }
    if let Some(parent) = filters.parent_id {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(Item::library_id.eq(parent)).select_column(Item::id)));
    }
    if larafin_item_query::restricted(&user) {
        cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(larafin_item_query::api_access::visible(&user).await?).select_column(Item::id)));
    }
    let start = filters.start_index;
    // Like Jellyfin, no limit or a limit of 0 lists every show.
    let limit = filters.limit.filter(|limit| *limit > 0);
    let (ids, total): (Vec<Uuid>, u64) = if filters.enable_rewatching {
        let (own, again) = tokio::try_join!(cursors.get(), SeriesProgress::rewatching(user.id, filters.series_id))?;
        let mut rows: Vec<(Uuid, Timestamp)> = own.into_iter().map(|row| (row.episode_id, row.last_played_at)).collect();
        let mut again: Vec<(Uuid, Timestamp)> = again.into_iter().map(|c| (c.2, c.5)).filter(|(_, at)| cutoff.is_none_or(|cut| *at >= cut)).collect();
        // The entries are the library's own items unless a parent or a restriction narrows them: only then are they read.
        if filters.parent_id.is_some() || larafin_item_query::restricted(&user) {
            let mut kept = Item::query().filter(Item::id.is_in(again.iter().map(|(id, _)| *id).collect::<Vec<_>>()));
            if let Some(parent) = filters.parent_id {
                kept = kept.filter(Item::library_id.eq(parent));
            }
            if larafin_item_query::restricted(&user) {
                kept = kept.filter(larafin_item_query::api_access::visible(&user).await?);
            }
            let kept: HashSet<Uuid> = kept.pluck(Item::id).await?.into_iter().collect();
            again.retain(|(id, _)| kept.contains(id));
        }
        rows.extend(again);
        rows.sort_by_key(|a| std::cmp::Reverse(a.1));
        let total = rows.len() as u64;
        (rows.into_iter().skip(start as usize).take(limit.map_or(usize::MAX, |l| l as usize)).map(|(id, _)| id).collect(), total)
    } else {
        let total = if !filters.enable_total_record_count { 0 } else { cursors.count().await? };
        let mut page = cursors.order_by(SeriesProgress::last_played_at.desc()).offset(start);
        if let Some(limit) = limit {
            page = page.limit(limit);
        }
        (page.get().await?.iter().map(|row| row.episode_id).collect(), total)
    };
    let total_record_count = if !filters.enable_total_record_count { 0 } else { total };
    let place: HashMap<Uuid, usize> = ids.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut episodes = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&ids)), &shape, &user).get().await?;
    episodes.sort_by_key(|e| place[&e.id]);
    let view = larafin_item_resources::view(&mut episodes, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: episodes.into_iter().map(ItemResource).collect(), total_record_count, start_index: start, owner_id: None }))
}
