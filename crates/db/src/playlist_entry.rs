use laravel::event::{Event, listener};
use laravel::model::{Created, Deleted, model};
use laravel::str::Uuid;

use crate::Item;

/// One item in a playlist; `id` is the PlaylistItemId clients use to remove or move it.
#[model(table = "playlist_entries")]
pub struct PlaylistEntry {
    pub id: Uuid,
    pub playlist_id: Uuid,
    pub item_id: Uuid,
    pub position: i32,
}

/// The item's search document lists the playlists it is in: an entry added or removed reindexes it.
#[listener]
pub(crate) async fn reindex_created_entry(event: Event<Created<PlaylistEntry>>) -> laravel::Result<()> {
    Item::reindex_after_commit(vec![event.model.item_id]).await
}

#[listener]
pub(crate) async fn reindex_deleted_entry(event: Event<Deleted<PlaylistEntry>>) -> laravel::Result<()> {
    Item::reindex_after_commit(vec![event.model.item_id]).await
}
