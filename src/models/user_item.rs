use laravel::model::{create, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::SeriesProgress;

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
    pub likes: Option<bool>,
    pub data_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One playback report: the position, when known, and the chosen tracks.
#[derive(Default)]
pub struct Playback {
    pub seconds: Option<i64>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub stopped: bool,
}

impl UserItem {
    /// Stores a report on the user's row for the item, creating it on first report. Stopping past 90 %
    /// marks it played and rewinds; stopping before 5 % forgets the position.
    pub async fn record(user_id: Uuid, item: &crate::models::Item, report: Playback) -> laravel::Result<UserItem> {
        let mut row = match UserItem::first_where(UserItem::user_id.eq(user_id) & UserItem::item_id.eq(item.id)).await? {
            Some(row) => row,
            None => create!(UserItem { user_id: user_id, item_id: item.id }).await?,
        };
        let mut seconds = report.seconds.unwrap_or(row.position_seconds as i64);
        let runtime = item.runtime_seconds.unwrap_or(0) as i64;
        let (mut played, mut play_count) = (row.played, row.play_count);
        if report.stopped && runtime > 0 {
            if seconds * 10 >= runtime * 9 {
                (played, play_count, seconds) = (true, play_count + 1, 0);
            } else if seconds * 20 < runtime {
                seconds = 0;
            }
        }
        let audio = report.audio_stream_index.or(row.audio_stream_index);
        let subtitle = report.subtitle_stream_index.or(row.subtitle_stream_index);
        update!(row { position_seconds: seconds as i32, played: played, play_count: play_count, last_played_at: laravel::now(), audio_stream_index: audio, subtitle_stream_index: subtitle }).await?;
        if let ("Episode", Some(series)) = (item.kind.as_str(), item.series_id) {
            SeriesProgress::sync(user_id, series).await?;
        }
        Ok(row)
    }
}
