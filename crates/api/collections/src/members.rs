//! The members of a collection: adding and removing them, and the collections that hold an item.

use laravel::db::{self, col};
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Item, User};
use larafin_ids::{csv_ids, parse_id};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::requests::{CollectionQuery, Holding};
use crate::sets::editable;

/// Syncs the documents of the members whose sets changed: each one lists its sets.
pub(crate) async fn reindex(ids: Vec<Uuid>) -> laravel::Result<()> {
    laravel::search::sync(Item::query().filter(Item::id.is_in(ids))).await
}

pub(crate) fn ids(query: &CollectionQuery) -> Vec<Uuid> {
    csv_ids(&query.ids)
}

/// The `ids` of add and remove, required as in Jellyfin (an empty value counts as missing).
pub(crate) fn required_ids(query: &CollectionQuery) -> laravel::Result<Vec<Uuid>> {
    if query.ids.is_empty() {
        return Err(laravel::abort(400));
    }
    Ok(ids(query))
}

/// `POST /collections/{id}/items?ids=`
pub async fn add(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<CollectionQuery>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let wanted = required_ids(&query)?;
    let set = editable(&user, &id).await?;
    let present: Vec<Uuid> = set.members().query().pluck(Item::id).await?;
    let added: Vec<Uuid> = wanted.into_iter().filter(|id| !present.contains(id)).collect();
    set.members().attach(added.clone()).await?;
    Item::refresh_members(vec![set.id]).await?;
    reindex(added).await?;
    Ok(NoContent)
}

/// `DELETE /collections/{id}/items?ids=`
pub async fn remove(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<CollectionQuery>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let members = required_ids(&query)?;
    let set = editable(&user, &id).await?;
    set.members().detach(members.clone()).await?;
    Item::refresh_members(vec![set.id]).await?;
    reindex(members).await?;
    Ok(NoContent)
}

/// `GET /items/{id}/collections?startIndex=&limit=`: the BoxSets that list the item; 404 when the user cannot see it.
pub async fn of_item(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<Holding>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    if !Item::query().filter(larafin_item_query::api_access::visible(&user).await? & Item::id.eq(id)).exists().await? {
        return Err(laravel::abort(404));
    }
    // As Jellyfin's GetCollectionsContainingItem(user): only the BoxSets the user may see.
    let base = Item::query().filter(Item::kind.eq("BoxSet") & Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").eq(id))) & larafin_item_query::api_access::visible(&user).await?);
    let total_record_count = base.clone().count().await?;
    let found = larafin_item_resources::eager(base.order_by(Item::sort_name.asc()).order_by(Item::name.asc()).offset(query.start_index), &shape, &user);
    let mut sets = match query.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let view = larafin_item_resources::view(&mut sets, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: sets.into_iter().map(ItemResource).collect(), total_record_count, start_index: query.start_index, owner_id: None }))
}
