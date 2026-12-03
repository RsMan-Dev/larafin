use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A tuner the channels come from: an M3U playlist (`m3u`) or an HDHomeRun device (`hdhomerun`).
#[model(table = "tuner_hosts")]
pub struct TunerHost {
    pub id: Uuid,
    pub kind: String,
    pub url: String,
    pub friendly_name: Option<String>,
    pub tuner_count: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
