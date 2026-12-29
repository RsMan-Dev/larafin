//! The recordings folders, and the groups Jellyfin still answers with nothing.

use laravel::http::NoContent;
use laravel::prelude::*;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Item, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_live_tv::Options;
use larafin_settings::server_id;

/// A folder or a series of recordings, in Jellyfin's minimal form.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MinimalItem {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: &'static str,
    media_type: &'static str,
    is_folder: bool,
}

/// `GET /live_tv/recordings/folders`: the recordings libraries the user may open.
pub async fn folders(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<larafin_item_query::View>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut out = Vec::new();
    for library in Options::load().await?.ensure_libraries().await?.iter().filter(|l| larafin_item_query::library_allowed(&user, Some(l.id))) {
        let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await?;
        out.push(larafin_item_query::view(library, children as i64, server_id(), &rules));
    }
    Ok(Json(Page { total_record_count: out.len() as u64, items: out, start_index: 0, owner_id: None }))
}

/// `GET /live_tv/recordings/groups` and `/series`: obsolete in Jellyfin, always empty.
pub async fn groups(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Page<MinimalItem>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    Ok(Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: None }))
}

/// `GET /live_tv/recordings/groups/{id}`: obsolete in Jellyfin, always 404.
pub async fn group(Authenticated(me): Authenticated<User>, Params(_): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    None::<NoContent>.or_abort(404)
}
