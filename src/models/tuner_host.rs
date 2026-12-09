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
    #[default]
    pub import_favorites_only: bool,
    #[default]
    pub allow_hw_transcoding: bool,
    #[default]
    pub allow_fmp4_transcoding_container: bool,
    #[default]
    pub allow_stream_sharing: bool,
    #[default]
    pub fallback_max_streaming_bitrate: i32,
    #[default]
    pub enable_stream_looping: bool,
    pub user_agent: Option<String>,
    #[default]
    pub ignore_dts: bool,
    #[default]
    pub read_at_native_framerate: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
