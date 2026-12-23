use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Transcoding {
    #[env("FFMPEG", default = "ffmpeg")]
    pub ffmpeg: String,
    #[env("YT_DLP", default = "yt-dlp")]
    pub yt_dlp: String,
    #[env("FFPROBE", default = "ffprobe")]
    pub ffprobe: String,
    /// The encoder without restarts (`hls::live`); empty: ffmpeg makes every stream.
    #[env("LARAFIN_ENCODER", default = "")]
    pub live_encoder: String,
    #[env("HLS_CACHE_MAX_BYTES", default = 10_737_418_240)]
    pub hls_cache_max_bytes: u64,
    #[env("TRANSCODE_DIR", default = "storage/transcodes")]
    pub transcode_dir: String,
}
