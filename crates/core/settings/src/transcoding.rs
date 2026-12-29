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
    /// The most the HLS cache keeps on disk, the oldest segments purged first. 10 GiB is a choice, not measured and not from a
    /// source: it bounds the disk the cache can take.
    #[env("HLS_CACHE_MAX_BYTES", default = 10_737_418_240)]
    pub hls_cache_max_bytes: u64,
    /// How long a link must carry a film's own rate before a stream made lighter goes back to the file. 180 s is a choice, not
    /// measured and not from a source: a link that recovers for a moment must not send the stream back to a rate it cannot hold.
    #[env("LARAFIN_DIRECT_AGAIN_SECONDS", seconds, default = 180)]
    pub direct_again: laravel::time::ExactDuration,
    #[env("TRANSCODE_DIR", default = "storage/transcodes")]
    pub transcode_dir: String,
}

#[cfg(test)]
mod tests {
    use super::Transcoding;
    use crate::env_of;

    #[test]
    fn the_tools_are_found_on_the_path_by_default() {
        let transcoding = Transcoding::from_env(&env_of(&[]));
        assert_eq!((transcoding.ffmpeg.as_str(), transcoding.ffprobe.as_str(), transcoding.yt_dlp.as_str()), ("ffmpeg", "ffprobe", "yt-dlp"));
    }

    #[test]
    fn the_encoder_without_restarts_is_off_by_default() {
        assert!(Transcoding::from_env(&env_of(&[])).live_encoder.is_empty());
    }

    #[test]
    fn the_hls_cache_is_ten_gibibytes_by_default() {
        assert_eq!(Transcoding::from_env(&env_of(&[])).hls_cache_max_bytes, 10 * 1024 * 1024 * 1024);
    }

    #[test]
    fn the_direct_link_check_lasts_three_minutes_by_default() {
        assert_eq!(Transcoding::from_env(&env_of(&[])).direct_again.as_secs(), 180);
    }

    #[test]
    fn the_direct_link_check_is_read_in_seconds() {
        assert_eq!(Transcoding::from_env(&env_of(&[("LARAFIN_DIRECT_AGAIN_SECONDS", "30")])).direct_again.as_secs(), 30);
    }

    #[test]
    fn a_direct_link_check_that_is_not_a_number_is_a_problem() {
        let env = env_of(&[("LARAFIN_DIRECT_AGAIN_SECONDS", "soon")]);
        Transcoding::from_env(&env);
        assert!(env.validate().is_err());
    }
}
