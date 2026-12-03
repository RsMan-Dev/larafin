use laravel::model::model;
use laravel::str::Uuid;

/// Who may see or edit a playlist; the owner's row has `is_owner` set.
#[model(table = "playlist_users")]
pub struct PlaylistUser {
    #[key]
    pub playlist_id: Uuid,
    pub user_id: Uuid,
    #[default]
    pub can_edit: bool,
    #[default]
    pub is_owner: bool,
}
