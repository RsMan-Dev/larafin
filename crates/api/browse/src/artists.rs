use std::collections::{HashMap, HashSet};

use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Item, LazyJson, User};
use larafin_item_query::{ItemQuery, conditions};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_names::Paging;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /artists`: the music artists by name.
pub async fn artists(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    artist_page(&user, query, page, shape, server_id(), false).await
}

/// `GET /artists/album_artists`: the music artists that have an album.
pub async fn album_artists(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    artist_page(&user, query, page, shape, server_id(), true).await
}

pub(crate) async fn artist_page(user: &User, query: ItemQuery, page: Paging, shape: Shape, server_id: &str, with_album: bool) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let mut conds = conditions(user, &query).await?;
    if with_album {
        // Jellyfin's album artists are the names in the album-artist lists of the items the query lets through.
        let names: HashSet<String> = conds.iter().cloned().fold(Item::query(), |q, c| q.filter(c)).pluck(Item::album_artist_list).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
        conds.push(Item::name.is_in(names.into_iter().collect::<Vec<String>>()));
    } else {
        // Jellyfin's artists are those of the tracks; an album's `Various Artists` is no artist of its own.
        // No `distinct()`: a JSON column has no equality in Postgres, so the names are deduplicated here.
        let names: HashSet<String> = Item::query().filter(Item::kind.eq("Audio")).pluck(Item::artists).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
        conds.push(Item::name.is_in(names.into_iter().collect::<Vec<String>>()));
    }
    conds.push(Item::kind.eq("MusicArtist"));
    if let Some(term) = page.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        conds.push(Item::search_name.contains(Item::search_key(term)));
    }
    let base = conds.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let start_index = page.start_index;
    let found = larafin_item_resources::eager(base.order_by(Item::sort_name).offset(start_index), &shape, user);
    let mut artists = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = larafin_item_resources::total_for(&shape, &counted, start_index, page.limit, artists.len()).await?;
    let mut view = larafin_item_resources::view(&mut artists, user, server_id, shape).await?;
    // One pass over the tracks: each artist of a track gets its run time, as Jellyfin sums it.
    let of_page = artists.iter().map(|a| Item::artists.json_contains(a.name.as_str())).reduce(|a, b| a | b);
    type TrackRow = (Option<LazyJson<Vec<String>>>, Option<i64>);
    let tracks: Vec<TrackRow> = match of_page {
        Some(of_page) => Item::query().filter(Item::kind.eq("Audio") & of_page).get().await?.into_iter().map(|t| (t.artists, t.duration_ticks)).collect(),
        None => Vec::new(),
    };
    let mut run_ticks: HashMap<String, i64> = HashMap::new();
    for (names, ticks) in tracks {
        for name in names.into_iter().flat_map(|j| j.value().clone()) {
            *run_ticks.entry(name).or_default() += ticks.unwrap_or(0);
        }
    }
    view.artist_run_ticks = artists.iter().filter_map(|a| run_ticks.get(&a.name).map(|t| (a.id, *t))).collect();
    Ok(Scoped(view, Page { items: artists.into_iter().map(ItemResource).collect(), total_record_count, start_index, owner_id: None }))
}
