use laravel::model::model;
use laravel::str::Uuid;

/// One item in a playlist; `id` is the PlaylistItemId clients use to remove or move it.
#[model(table = "playlist_entries")]
pub struct PlaylistEntry {
    pub id: Uuid,
    pub playlist_id: Uuid,
    pub item_id: Uuid,
    pub position: i32,
}
