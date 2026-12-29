//! The views at the top of a user's library: their libraries, the merged groups, Live TV, Playlists and Folders, as `GET /UserViews` lists them.
use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::api_access::visible;
use crate::libraries::{group_name, grouped, library_views};
use crate::playlists::playlists_view_id;
use crate::view::{View, folder};
use larafin_accounts::UserChoice;
use larafin_db::{Item, TunerHost, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_settings::server_id;

/// `GET /UserViews`: one entry per library the user may open, the grouped libraries merged by kind.
pub async fn user_views(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<View>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let user = choice.user(me).await?;
    // Independent reads, pipelined on the connection: one round trip for all of them.
    let (mut items, groups, kinds, live) = tokio::try_join!(
        library_views(server_id(), Some(user.clone())),
        grouped(user.clone()),
        kind_counts(user.clone()),
        live_tv_view(user.clone(), server_id()),
    )?;
    let boxsets = kinds.get("BoxSet").is_some_and(|n| *n > 0);
    let playlists = kinds.get("Playlist").copied().unwrap_or(0);
    let libraries = items.len() as i64;
    let mut merged = Vec::new();
    for (kind, id, members) in groups {
        let members: Vec<String> = members.iter().map(|l| l.simple().to_string()).collect();
        let children = items.iter().filter(|v| members.contains(&v.base.id.to_string())).filter_map(|v| v.base.child_count).sum::<u64>();
        items.retain(|v| !members.contains(&v.base.id.to_string()));
        merged.push(folder(id.simple().to_string(), group_name(&kind), "UserView", Some(kind.as_str()), user.created_at.to_string(), children as i64, server_id(), &rules));
    }
    // As Jellyfin 12, the collections and playlists views show once the user can see one of their items.
    items.retain(|v| boxsets || v.collection_type.as_deref() != Some("boxsets"));
    let playlists = (playlists > 0).then(|| folder(playlists_view_id(&user).simple().to_string(), "Playlists", "UserView", Some("playlists"), user.created_at.to_string(), playlists, server_id(), &rules));
    let folders = larafin_preferences::saved("system")["EnableFolderView"].as_bool().unwrap_or(false)
        .then(|| folder(folders_view_id().simple().to_string(), "Folders", "UserView", Some("folders"), user.created_at.to_string(), libraries, server_id(), &rules));
    let extra = merged.into_iter().map(Some).chain([live, playlists, folders]).flatten();
    for view in extra {
        items.insert(items.partition_point(|v| v.sort_name < view.sort_name), view);
    }
    let total_record_count = items.len() as u64;
    Ok(Json(Page { items, total_record_count, start_index: 0, owner_id: None }))
}

/// Jellyfin's internal Live TV folder: a view for the users with Live TV access, once a tuner exists.
pub async fn live_tv_view(user: User, server_id: &str) -> laravel::Result<Option<View>> {
    let rules = larafin_db::current_sort_rules().await?;
    let first = TunerHost::query().order_by(TunerHost::created_at).first().await?;
    let Some(tuner) = first.filter(|_| larafin_db::policy(&user).enable_live_tv_access) else { return Ok(None) };
    let id = larafin_db::name_id::name_id("UserView", "livetv").simple().to_string();
    let name = larafin_server_text::server("HeaderLiveTV", &[]).await?;
    Ok(Some(folder(id, &name, "UserView", Some("livetv"), larafin_item_resources::ticks_text(&tuner.created_at), 0, server_id, &rules)))
}

/// The visible BoxSets and Playlists of the user, counted by kind in one query.
async fn kind_counts(user: User) -> laravel::Result<HashMap<String, i64>> {
    let rows: Vec<KindCount> = db::table("items").select(("kind", col("*").count().alias("total"))).filter(Item::kind.is_in(["BoxSet", "Playlist"]) & visible(&user).await?).group_by(["kind"]).get().await?;
    Ok(rows.into_iter().map(|r| (r.kind, r.total)).collect())
}

/// The Folders view's id, a name id of a fixed name as Live TV's.
pub fn folders_view_id() -> Uuid {
    larafin_db::name_id::name_id("UserView", "folders")
}

#[derive(db::FromRow)]
struct KindCount {
    kind: String,
    total: i64,
}
