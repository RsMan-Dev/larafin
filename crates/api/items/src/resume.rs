use std::collections::{HashMap, HashSet};

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_accounts::UserChoice;
use larafin_db::{Device, Item, Library, SeriesProgress, User};
use larafin_ids::parse_id;
use larafin_item_query::api_access::visible;
use larafin_item_query::{ItemQuery, conditions, library_allowed, restricted};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /user_items/resume`: the shows in progress, at their cursor, and the other videos with a saved position, most recent first; like Jellyfin, played ones count too.
pub async fn resume(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // Every playable item here is a video: an audio or book row is empty.
    let videos = query.media_types.as_deref().is_none_or(|types| types.is_empty() || larafin_media_source::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video")));
    if !videos {
        return Ok(Scoped(larafin_item_resources::view(&mut [], &user, server_id(), shape).await?, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None }));
    }
    let types = |list: Option<&str>| larafin_media_source::csv(list.unwrap_or_default());
    let (include, exclude) = (types(query.include_item_types.as_deref()), types(query.exclude_item_types.as_deref()));
    let keeps = |kind: &str| (include.is_empty() || include.iter().any(|t| t == kind)) && !exclude.iter().any(|t| t == kind);
    let limited = restricted(&user);
    let mut found: Vec<(Option<Timestamp>, Uuid)> = Vec::new();
    if keeps("Episode") {
        let mut cursors = SeriesProgress::query().filter(SeriesProgress::user_id.eq(user.id));
        if limited {
            cursors = cursors.filter(SeriesProgress::episode_id.is_in(Item::query().filter(visible(&user).await?).select_column(Item::id)));
        }
        found.extend(cursors.get().await?.into_iter().map(|row| (Some(row.last_played_at), row.episode_id)));
    }
    // From the user's few rows in progress, never from every item of the library.
    let mut others = db::table("user_item")
        .join("items", col("items.id").eq(col("user_item.item_id")))
        .select(["user_item.last_played_at", "user_item.item_id"])
        .filter(col("user_item.user_id").eq(user.id) & col("user_item.position_ms").gt(0) & col("items.kind").ne("Episode"));
    if !include.is_empty() {
        others = others.filter(col("items.kind").is_in(&include));
    }
    if !exclude.is_empty() {
        others = others.filter(!col("items.kind").is_in(&exclude));
    }
    if limited {
        others = others.filter(col("user_item.item_id").is_in(Item::query().filter(visible(&user).await?).select_column(Item::id)));
    }
    found.extend(others.get::<(Option<Timestamp>, Uuid)>().await?);
    // As Jellyfin's resume: a parent or a term scopes the list recursively; without a parent, the libraries Latest excludes stay out.
    let excluded: Vec<Uuid> = if query.parent_id.is_none() { user.configuration.as_ref().map(|c| c.value().latest_items_excludes.iter().filter_map(|id| parse_id(id)).collect()).unwrap_or_default() } else { Vec::new() };
    let narrowed = query.parent_id.is_some() || query.search_term.is_some();
    if narrowed || !excluded.is_empty() {
        let mut keep = Item::query().filter(Item::id.is_in(found.iter().map(|f| f.1).collect::<Vec<_>>()));
        if narrowed {
            keep = conditions(&user, &ItemQuery { recursive: Some(true), ..query.clone() }).await?.into_iter().fold(keep, |q, c| q.filter(c));
        }
        if !excluded.is_empty() {
            let libraries: Vec<Uuid> = Library::query().get().await?.into_iter().filter(|l| library_allowed(&user, Some(l.id)) && !excluded.contains(&l.id)).map(|l| l.id).collect();
            keep = keep.filter(Item::library_id.is_in(libraries));
        }
        let kept: HashSet<Uuid> = keep.pluck(Item::id).await?.into_iter().collect();
        found.retain(|f| kept.contains(&f.1));
    }
    // As Jellyfin's excludeActiveSessions: what the user's devices play now steps aside.
    if query.exclude_active_sessions.unwrap_or(false) {
        let devices = Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null()).pluck(Device::id).await?;
        let (_, _, _, playing) = larafin_sessions::session_state(&devices).await?;
        let playing: HashSet<Uuid> = playing.into_iter().flatten().map(|p| p.item).collect();
        found.retain(|f| !playing.contains(&f.1));
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    let start = query.start_index as usize;
    let page: Vec<Uuid> = found.iter().skip(start).take(query.limit.map_or(usize::MAX, |l| l as usize)).map(|f| f.1).collect();
    let total_record_count = if shape.total() { found.len() } else { start + page.len() } as u64;
    let place: HashMap<Uuid, usize> = page.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    let mut items = larafin_item_resources::eager(Item::query().filter(Item::id.is_in(&page)), &shape, &user).get().await?;
    items.sort_by_key(|e| place[&e.id]);
    let view = larafin_item_resources::view(&mut items, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: items.into_iter().map(ItemResource).collect(), total_record_count, start_index: start as u64, owner_id: None }))
}
