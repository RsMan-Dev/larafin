use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::json;

use crate::jellyfin::resources::parse_id;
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
    let set = create!(Item { library_id: Some(library.id), kind: "BoxSet", sort_name: name.to_lowercase(), name: name }).await?;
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
