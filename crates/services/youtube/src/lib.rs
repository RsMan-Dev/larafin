//! YouTube trailers for the extensions: their tracks, relayed and never kept, and the search for an item's trailer.

mod innertube;
mod search;
mod youtube;
mod ytdlp;
#[cfg(test)]
mod testing;

use laravel::config::Section;
use laravel::container::{Registrar, singleton};
use laravel::foundation::ServiceProvider;
use larafin_settings::Transcoding;

pub use search::Found;
pub use youtube::{YouTube, valid};

/// Registers `YouTube`, with the yt-dlp and the folder of the transcoding settings.
pub struct YouTubeServiceProvider;

impl ServiceProvider for YouTubeServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}

#[singleton]
async fn youtube(transcoding: Section<Transcoding>) -> laravel::Result<YouTube> {
    Ok(YouTube::new(&transcoding.yt_dlp, &transcoding.transcode_dir))
}
