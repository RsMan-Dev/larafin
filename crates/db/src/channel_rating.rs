use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A like (`likes`) or dislike on a channel. `channel_id` is the 32-hex id Jellyfin serves the channel under.
#[model(table = "channel_ratings")]
pub struct ChannelRating {
    pub id: i64,
    pub user_id: Uuid,
    pub channel_id: String,
    pub likes: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
