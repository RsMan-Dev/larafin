use laravel::model::model;
use laravel::str::Uuid;

/// Who may see or edit a playlist; the owner's row has `is_owner` set.
#[model(table = "playlist_users")]
#[serde(rename_all = "PascalCase")]
#[derive(schemars::JsonSchema)]
pub struct PlaylistUser {
    #[key]
    #[serde(skip_serializing)]
    pub playlist_id: Uuid,
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub user_id: Uuid,
    #[default]
    pub can_edit: bool,
    #[default]
    #[serde(skip_serializing)]
    pub is_owner: bool,
}
