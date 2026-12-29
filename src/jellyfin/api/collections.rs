use crate::jellyfin::api::users::UserChoice;
use laravel::db::{self, col};
use laravel::model::create;
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use larafin_settings::server_id;
use crate::jellyfin::api::{items, listing::{self, Page}};
use crate::jellyfin::resources::{csv_ids, parse_id};
use crate::jellyfin::shape::Shape;

use crate::models::{Item, Library, User};
use crate::policies::AdminPolicy;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CollectionQuery {
    name: Option<String>,
    #[serde(default)]
    ids: String,
    #[serde(default)]
    is_locked: bool,
}

/// Syncs the documents of the members whose sets changed: each one lists its sets.
async fn reindex(ids: Vec<Uuid>) -> laravel::Result<()> {
    laravel::search::sync(Item::query().filter(Item::id.is_in(ids))).await
}

fn ids(query: &CollectionQuery) -> Vec<Uuid> {
    csv_ids(&query.ids)
}

/// The `ids` of add and remove, required as in Jellyfin (an empty value counts as missing).
fn required_ids(query: &CollectionQuery) -> laravel::Result<Vec<Uuid>> {
    if query.ids.is_empty() {
        return Err(laravel::abort(400));
    }
    Ok(ids(query))
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let id = parse_id(id).or_abort(404)?;
    Item::first_where(Item::id.eq(id) & Item::kind.eq("BoxSet")).await?.or_abort(404)
}

/// The id of a new collection or playlist.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Created {
    pub id: String,
}

/// `POST /collections?name=&ids=`: a new BoxSet in the collections library.
pub async fn store(Authenticated(user): Authenticated<User>, Query(query): Query<CollectionQuery>) -> laravel::Result<Json<Created>> {
    let rules = crate::models::current_sort_rules().await?;
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let name = query.name.clone().filter(|n| !n.trim().is_empty()).or_abort(400)?;
    let library = match Library::first_where(Library::kind.eq("boxsets")).await? {
        Some(library) => library,
        None => create!(Library { name: "Collections", kind: "boxsets", paths: laravel::db::Json(vec![]) }).await?,
    };
    let set = create!(Item { library_id: Some(library.id), kind: "BoxSet", sort_name: rules.key(&name), name: name, lock_data: query.is_locked }).await?;
    let members = ids(&query);
    set.members().attach(members.clone()).await?;
    Item::refresh_members(vec![set.id]).await?;
    reindex(members).await?;
    Ok(Json(Created { id: set.id.simple().to_string() }))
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

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
}

/// `GET /items/{id}/collections?startIndex=&limit=`: the BoxSets that list the item; 404 when the user cannot see it.
pub async fn of_item(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<Holding>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    if !Item::query().filter(items::visible(&user).await? & Item::id.eq(id)).exists().await? {
        return Err(laravel::abort(404));
    }
    // As Jellyfin's GetCollectionsContainingItem(user): only the BoxSets the user may see.
    let base = Item::query().filter(Item::kind.eq("BoxSet") & Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").eq(id))) & items::visible(&user).await?);
    let total_record_count = base.clone().count().await?;
    let found = listing::eager(base.order_by(Item::sort_name.asc()).order_by(Item::name.asc()).offset(query.start_index), &shape, &user);
    let mut sets = match query.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let view = listing::view(&mut sets, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: sets.into_iter().map(ItemResource).collect(), total_record_count, start_index: query.start_index, owner_id: None }))
}
