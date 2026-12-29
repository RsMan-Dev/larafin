use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A favorite on a person, genre or studio. `name_id` is the 32-hex id Jellyfin serves them under.
#[model(table = "name_favorites")]
pub struct NameFavorite {
    pub id: i64,
    pub user_id: Uuid,
    pub name_id: String,
    pub data_key: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
