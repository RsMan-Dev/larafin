use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A file the recorder writes for a timer, `path` relative to the media disk; `status` is `InProgress` or `Completed`.
#[model(table = "recordings")]
pub struct Recording {
    pub id: Uuid,
    pub timer_id: Option<Uuid>,
    pub series_timer_id: Option<Uuid>,
    pub channel_id: Option<Uuid>,
    pub name: String,
    pub episode_title: Option<String>,
    pub overview: Option<String>,
    pub path: String,
    pub start_date: Timestamp,
    pub end_date: Timestamp,
    pub status: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
