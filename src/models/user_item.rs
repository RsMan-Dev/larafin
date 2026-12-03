use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model(table = "user_item")]
pub struct UserItem {
    pub id: i64,
    pub user_id: Uuid,
    pub item_id: Uuid,
    #[default]
    pub played: bool,
    #[default]
    pub play_count: i32,
    #[default]
    pub position_seconds: i32,
    #[default]
    pub is_favorite: bool,
    pub last_played_at: Option<Timestamp>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
