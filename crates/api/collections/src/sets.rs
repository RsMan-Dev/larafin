//! Creating a collection, and finding one the user may change.

use laravel::model::create;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, Item, Library, User};
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_libraries::Created;

use crate::members::{ids, reindex};
use crate::requests::CollectionQuery;

pub(crate) async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_collections, ()).await?;
    let id = parse_id(id).or_abort(404)?;
    Item::first_where(Item::id.eq(id) & Item::kind.eq("BoxSet")).await?.or_abort(404)
}

/// `POST /collections?name=&ids=`: a new BoxSet in the collections library.
pub async fn store(Authenticated(user): Authenticated<User>, Query(query): Query<CollectionQuery>) -> laravel::Result<Json<Created>> {
    let rules = larafin_db::current_sort_rules().await?;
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
