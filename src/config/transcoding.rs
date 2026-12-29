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
    /// How long a link must carry a film's own rate before a stream made lighter goes back to the file.
    #[env("LARAFIN_DIRECT_AGAIN_SECONDS", seconds, default = 180)]
    pub direct_again: laravel::time::ExactDuration,
    #[env("TRANSCODE_DIR", default = "storage/transcodes")]
    pub transcode_dir: String,
}
