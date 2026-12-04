use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A slot to record on a channel, from a programme or by hand; `status` is `New`, `InProgress`, `Completed`, `Cancelled` or `Error`.
#[model(table = "timers")]
pub struct Timer {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub program_id: Option<Uuid>,
    pub series_timer_id: Option<Uuid>,
    pub name: String,
    pub start_date: Timestamp,
    pub end_date: Timestamp,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub status: String,
    #[default]
    pub priority: i32,
    #[default]
    pub keep_until: String,
    #[default]
    pub retry_count: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
