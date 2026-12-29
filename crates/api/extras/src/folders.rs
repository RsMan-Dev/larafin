use std::collections::HashMap;

use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{Item, Library, User};
use larafin_ids::parse_id;
use larafin_item_query::{View, root_id};
use larafin_item_resources::{ItemResource, ItemView, NameId, Shape};
use larafin_json::Json;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /items/root`: the user's root folder, parent of the library views.
pub async fn root(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<View>> {
    let user = choice.user(me).await?;
    Ok(Json(root_folder(&user, server_id()).await?))
}

pub(crate) async fn root_folder(user: &User, server_id: &str) -> laravel::Result<View> {
    let rules = larafin_db::current_sort_rules().await?;
    let first = Library::query().order_by(Library::created_at).first().await?;
    let created = first.map(|l| l.created_at.to_string()).unwrap_or_default();
    // The children are the libraries the user may open.
    let libraries = match larafin_item_query::library_rule(user) {
        Some((true, ids)) => Library::query().filter(Library::id.is_not_in(ids)),
        Some((false, ids)) => Library::query().filter(Library::id.is_in(ids)),
        None => Library::query(),
    };
    let mut root = larafin_item_query::folder(root_id(), "Media Folders", "UserRootFolder", None, created, libraries.count().await? as i64, server_id, &rules);
    root.parent_id = Some(None);
    Ok(root)
}

/// An ancestor is an item resource, a library or the root folder.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Ancestor {
    Item(Box<ItemResource>),
    Folder(Box<View>),
}

/// `GET /items/{id}/ancestors`: parents up to the library then the root folder, nearest first.
pub async fn ancestors(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<Ancestor>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let user = choice.user(me).await?;
    let mut item = larafin_item_query::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    let mut parents = Vec::new();
    // An episode names its season and its series: one query reads both.
    let near: Vec<Uuid> = [item.parent_id, item.series_id].into_iter().flatten().collect();
    let mut known: HashMap<Uuid, Item> = if near.is_empty() { HashMap::new() } else { Item::query().filter(Item::id.is_in(&near)).get().await?.into_iter().map(|i| (i.id, i)).collect() };
    while let Some(parent) = item.parent_id.or(item.series_id.filter(|s| *s != item.id && item.kind == "Season")) {
        let found = match known.remove(&parent) { Some(found) => Some(found), None => Item::find(parent).await? };
        let Some(found) = found else { break };
        parents.push(found.clone());
        item = found;
    }
    let view = larafin_item_resources::view(&mut parents, &user, server_id(), Shape::full()).await?;
    let mut out: Vec<Ancestor> = parents.into_iter().map(|i| Ancestor::Item(Box::new(ItemResource(i)))).collect();
    if let Some(library) = item.library_id.map(Library::find)
        && let Some(library) = library.await? {
            let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await?;
            out.push(Ancestor::Folder(Box::new(larafin_item_query::view(&library, children as i64, server_id(), &rules))));
        }
    out.push(Ancestor::Folder(Box::new(root_folder(&user, server_id()).await?)));
    Ok(Scoped(view, out))
}

/// `GET /user_views/grouping_options`: the user's movie and show libraries, by name.
pub async fn grouping_options(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Vec<NameId>>> {
    let user = choice.user(me).await?;
    let libraries = Library::query().order_by(Library::name).get().await?;
    Ok(Json(
        libraries
            .into_iter()
            .filter(|l| matches!(l.kind.as_str(), "movies" | "tvshows" | "") && larafin_item_query::library_allowed(&user, Some(l.id)))
            .map(|l| NameId { name: l.name, id: l.id.simple().to_string() })
            .collect(),
    ))
}
