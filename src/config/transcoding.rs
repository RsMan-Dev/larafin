use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Transcoding {
    #[env("FFMPEG", default = "ffmpeg")]
    pub ffmpeg: String,
    #[env("FFPROBE", default = "ffprobe")]
    pub ffprobe: String,
}
