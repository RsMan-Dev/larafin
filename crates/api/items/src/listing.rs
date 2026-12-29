use laravel::prelude::*;
use laravel::db::{Condition, col};
use laravel::str::Uuid;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Channel, Item, User};
use larafin_ids::{csv_ids, parse_id};
use larafin_item_detail::{Detail, show};
use larafin_item_query::api_access::visible;
use larafin_item_query::{ItemQuery, Parent, View, conditions, folders_view_id, library_allowed, library_of, library_views, may_see, order_by_sort, playlists_folder, searched, split_conditions};
use larafin_item_resources::{ItemResource, Page, Shape};
use larafin_json::Json;
use larafin_openapi::UseApi;
use larafin_settings::server_id;

use crate::engine::engine_page;

/// What `GET /items` answers: the user's root folders when nothing is asked under a parent, else a page of items.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Listing {
    Roots(Page<View>),
    Items(Page<ItemResource>),
    Found(Page<larafin_item_search::Found>),
}

/// `GET /Library/MediaFolders`: one entry per library.
pub async fn views(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Page<View>>> {
    // As Jellyfin's RequiresElevation: the libraries' paths and ids are the administrators' to see.
    me.authorize(AdminPolicy::manage, ()).await?;
    let items: Vec<View> = library_views(server_id(), None).await?.into_iter().map(View::without_user).collect();
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// Whether the user may open the folder at `id`: its library, or the item itself. An unknown id is the user's root, open to all.
pub(crate) async fn parent_visible(user: &User, id: Uuid) -> laravel::Result<bool> {
    match library_of(id).await? {
        Some((library, _)) => Ok(library_allowed(user, Some(library.id))),
        None => Ok(match Item::find(id).await? {
            Some(item) => may_see(user, &item).await?,
            None => true,
        }),
    }
}

/// The SQL conditions and, when the engine can run them all, the engine's (without `visible`, see `engine_conditions`),
/// from one reading of the parent.
pub(crate) async fn conditions_and_engine(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<(Vec<Condition>, Option<Vec<Condition>>)> {
    let (mut conds, engine, complete) = split_conditions(user, query, parent).await?;
    conds.push(visible(user).await?);
    let complete = complete && query.search_term.is_none();
    Ok((conds, complete.then_some(engine)))
}

/// TrailersController: the items listing restricted to trailers, for the user asked.
pub async fn trailers(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, shape: Query<Shape>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    query.include_item_types = Some("Trailer".into());
    index(Authenticated(me), Query(choice), Query(query), shape).await
}

/// `GET /items`: a filtered, sorted page of items.
pub async fn index(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, Query(shape): Query<Shape>) -> laravel::Result<UseApi<Response, Json<Listing>>> {
    let user = choice.user(me).await?;
    if query.include_item_types.as_deref() == Some("TvChannel") {
        return Ok(larafin_live_tv::channel_page(&user, query.start_index, query.limit, &Default::default(), true, server_id()).await?.into_response().into());
    }
    if let Some(id) = query.parent_id.as_deref().and_then(parse_id) {
        // As Jellyfin's IsVisible on the parent: a folder the user may not open answers 401, not an empty page.
        if !parent_visible(&user, id).await? {
            return Err(laravel::abort(401));
        }
        // As Jellyfin, a library lists its items recursively when a type is asked and Recursive is not given.
        if query.recursive.is_none() && query.include_item_types.as_deref().is_some_and(|t| !t.is_empty()) && matches!(library_of(id).await?, Some((l, None)) if l.id == id) {
            query.recursive = Some(true);
        }
    }
    // Like Jellyfin, no parent, recursion, ids or filter (`HasFilters` makes the root a search): the user's root folders.
    // The Folders view (EnableFolderView) lists the libraries too, without the playlists folder.
    let folders = query.parent_id.as_deref().and_then(parse_id) == Some(folders_view_id());
    if folders || (query.parent_id.as_deref().and_then(parse_id).is_none() && query.recursive != Some(true) && query.ids.is_none() && !query.has_filters()) {
        let mut items = library_views(server_id(), Some(user.clone())).await?;
        if !folders {
            items.push(playlists_folder(&user, server_id()).await?);
        }
        let items: Vec<View> = items.into_iter().map(|v| v.shaped(&shape)).collect();
        let total_record_count = items.len() as u64;
        return Ok(Json(Listing::Roots(Page { items, total_record_count, start_index: 0, owner_id: None })).into_response().into());
    }
    if let Some(term) = searched(&query) {
        let (view, persons, found) = larafin_item_search::items(&user, &query, term, shape, server_id()).await?;
        return Ok(view.scope(|| persons.scope(|| Json(Listing::Found(found)).into_response())).into());
    }
    // As Jellyfin, ids also reach Live TV channels, which have their own table.
    // shortcut: ids mixing channels and items answer the channels only; merge the two if a client asks for both.
    if let Some(ids) = query.ids.as_deref() {
        let channels = Channel::query().filter(Channel::id.is_in(csv_ids(ids))).get().await?;
        if !channels.is_empty() {
            let total = channels.len() as u64;
            return Ok(larafin_live_tv::paged(channels, total, 0, &user, server_id(), true).await?.into_response().into());
        }
        let wanted: Vec<Uuid> = csv_ids(ids);
        if let Some(programs) = larafin_live_tv::program_page(&wanted, &user, server_id()).await? {
            return Ok(programs.into_response().into());
        }
    }
    if let Some((mut items, order, total_record_count)) = engine_page(&user, &query, &shape).await? {
        let start_index = query.start_index;
        let view = larafin_item_resources::view(&mut items, &user, server_id(), shape).await?;
        // `order` holds each index once, so every item is taken once, in the engine's order.
        let mut slots: Vec<Option<Item>> = items.into_iter().map(Some).collect();
        let ordered: Vec<ItemResource> = order.iter().filter_map(|&i| slots[i].take().map(ItemResource)).collect();
        // `Listing` is untagged, so `Page<ItemResource>` is the same JSON as its `Items` variant.
        return Ok(view.scope(|| Json(Page { items: ordered, total_record_count, start_index, owner_id: None }).into_response()).into());
    }
    let base = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let counted = base.clone();
    let descending = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default()).first().is_some_and(|o| o == "Descending");
    let start_index = query.start_index;
    let items = order_by_sort(base, query.sort_by.as_deref(), query.sort_order.as_deref(), &user);
    // SortName settles ties, then the id, as the engine does, so that the pages never overlap.
    let items = larafin_item_resources::eager(items.order_by(if descending { col("sort_name").desc() } else { col("sort_name").asc() }).order_by(Item::id.asc()), &shape, &user);
    let mut items = match query.limit {
        Some(limit) => items.offset(start_index).limit(limit),
        None => items.offset(start_index),
    }
    .get()
    .await?;
    let total_record_count = larafin_item_resources::total_for(&shape, &counted, start_index, query.limit, items.len()).await?;
    let view = larafin_item_resources::view(&mut items, &user, server_id(), shape).await?;
    let items = items.into_iter().map(ItemResource).collect();
    Ok(view.scope(|| Json(Listing::Items(Page { items, total_record_count, start_index, owner_id: None })).into_response()).into())
}

/// `GET /users/{user_id}/items/{id}`: the user comes from the token, not the path.
pub async fn show_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    show(user, Query(UserChoice::default()), Params(id), request).await
}
