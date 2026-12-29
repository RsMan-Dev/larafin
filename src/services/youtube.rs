//! The YouTube service of the extension routes, built from the transcoding configuration: its yt-dlp and its folder.

use laravel::config::Section;
use laravel::container::singleton;
use larafin_youtube::YouTube;

use crate::config::transcoding::Transcoding;

#[singleton]
async fn youtube(transcoding: Section<Transcoding>) -> laravel::Result<YouTube> {
    Ok(YouTube::new(&transcoding.yt_dlp, &transcoding.transcode_dir))
}
