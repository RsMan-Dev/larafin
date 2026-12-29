//! The Playlists folder, its ids, and which playlists a user may read.
use laravel::db::Condition;
use laravel::str::Uuid;

use crate::api_access::visible;
use crate::view::{View, folder};
use larafin_db::{Item, PlaylistUser, User};

/// Jellyfin's id for its playlists folder under the default data path: `GetNewItemId("data\\playlists", PlaylistsFolder)`.
pub fn playlists_id() -> Uuid {
    larafin_db::name_id::guid("Emby.Server.Implementations.Playlists.PlaylistsFolderdata\\playlists")
}

/// The user's own view of the playlists folder, as Jellyfin's `GetNamedViewId`.
pub fn playlists_view_id(user: &User) -> Uuid {
    larafin_db::name_id::guid(&format!("MediaBrowser.Controller.Entities.UserView38_namedview_{}{}playlists", user.id.simple(), playlists_id().simple()))
}

/// The user's playlists folder, the last root entry of a user's listing, as Jellyfin's `ManualPlaylistsFolder`.
pub async fn playlists_folder(user: &User, server_id: &str) -> laravel::Result<View> {
    let rules = larafin_db::current_sort_rules().await?;
    let children = Item::query().filter(Item::kind.eq("Playlist") & visible(user).await?).count().await?;
    let id = playlists_id().simple().to_string();
    Ok(View { parent_id: Some(Some(crate::extras::root_id())), ..folder(id, "Playlists", "ManualPlaylistsFolder", Some("playlists"), user.created_at.to_string(), children as i64, server_id, &rules) })
}

/// The playlists `user` may read: the open ones, and the user's own.
pub async fn readable(user: &User) -> laravel::Result<Condition> {
    let own = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).pluck(PlaylistUser::playlist_id).await?;
    let open = Item::kind.ne("Playlist") | Item::open_access.eq(true);
    Ok(if own.is_empty() { open } else { open | Item::id.is_in(own) })
}
