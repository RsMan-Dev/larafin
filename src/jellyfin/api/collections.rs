use laravel::db::{self, col};
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::{items, listing};
use crate::jellyfin::resources::parse_id;
use crate::jellyfin::shape::Shape;
use laravel::config::Section;

use crate::models::{Item, Library, User};
use crate::policies::AdminPolicy;

#[laravel::query]
pub struct CollectionQuery {
    name: Option<String>,
    ids: Option<String>,
}

fn ids(query: &CollectionQuery) -> Vec<Uuid> {
    query.ids.as_deref().unwrap_or_default().split(',').filter_map(parse_id).collect()
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let id = parse_id(id).or_abort(404)?;
    Item::first_where(Item::id.eq(id) & Item::kind.eq("BoxSet")).await?.or_abort(404)
}

/// `POST /collections?name=&ids=`: a new BoxSet in the collections library.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Created {
    id: String,
}

pub async fn store(Authenticated(user): Authenticated<User>, Query(query): Query<CollectionQuery>) -> laravel::Result<Json<Created>> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let name = query.name.clone().filter(|n| !n.trim().is_empty()).or_abort(400)?;
    let library = match Library::first_where(Library::kind.eq("boxsets")).await? {
        Some(library) => library,
        None => create!(Library { name: "Collections", kind: "boxsets", paths: laravel::db::Json(vec![]) }).await?,
    };
    let set = create!(Item { library_id: Some(library.id), kind: "BoxSet", sort_name: Item::sort_key(&name), name: name }).await?;
    set.members().attach(ids(&query)).await?;
    Ok(Json(Created { id: set.id.simple().to_string() }))
}

/// `POST /collections/{id}/items?ids=`
pub async fn add(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<CollectionQuery>) -> laravel::Result<StatusCode> {
    let set = editable(&user, &id).await?;
    let present: Vec<Uuid> = set.members().query().pluck(Item::id).await?;
    set.members().attach(ids(&query).into_iter().filter(|id| !present.contains(id)).collect::<Vec<_>>()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /collections/{id}/items?ids=`
pub async fn remove(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<CollectionQuery>) -> laravel::Result<StatusCode> {
    editable(&user, &id).await?.members().detach(ids(&query)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[laravel::query]
pub struct Holding {
    start_index: Option<u64>,
    limit: Option<u64>,
}

/// The collections holding an item, by sort name, as Jellyfin's; `StartIndex` is 0 when not asked, as `QueryResult` makes it.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Holders {
    items: Vec<Item>,
    total_record_count: u64,
    start_index: u64,
}

/// `GET /items/{id}/collections?startIndex=&limit=`: the BoxSets that list the item; 404 when the user cannot see it.
pub async fn of_item(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Holding>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Response> {
    let id = parse_id(&id).or_abort(404)?;
    if !Item::query().filter(items::visible(&user).await? & Item::id.eq(id)).exists().await? {
        return Err(laravel::abort(404));
    }
    let base = Item::query().filter(Item::kind.eq("BoxSet") & Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").eq(id))));
    let total_record_count = base.clone().count().await?;
    let found = base.order_by(Item::sort_name.asc()).order_by(Item::name.asc()).offset(query.start_index.unwrap_or(0));
    let mut sets = match query.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let view = listing::view(&mut sets, &user, &server.id, shape).await?;
    Ok(view.scope(|| Json(Holders { items: sets, total_record_count, start_index: query.start_index.unwrap_or(0) }).into_response()))
}
