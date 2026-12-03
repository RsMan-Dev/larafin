use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model(table = "user_item")]
#[serde(rename_all = "PascalCase")]
pub struct UserItem {
    #[serde(skip)]
    pub id: i64,
    #[serde(skip)]
    pub user_id: Uuid,
    pub item_id: Uuid,
    #[default]
    pub played: bool,
    #[default]
    pub play_count: i32,
    #[default]
    #[serde(rename = "PlaybackPositionTicks")]
    pub position_ticks: i64,
    #[default]
    pub is_favorite: bool,
    #[serde(rename = "LastPlayedDate")]
    pub last_played_at: Option<Timestamp>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    #[serde(skip)]
    pub created_at: Timestamp,
    #[serde(skip)]
    pub updated_at: Timestamp,
}
