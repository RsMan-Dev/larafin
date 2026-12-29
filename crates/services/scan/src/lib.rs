//! Reads a library's folders into items: which files are media, what each one is (ffprobe, NFO, sidecar and embedded data), and what a scan changes.

mod artwork;
mod books;
mod disc_media;
mod embedded;
mod exif;
mod extras;
mod moved;
mod music;
mod music_videos;
mod photos;
mod probe;
mod provider;
mod scan;
mod sidecar;

pub use music::lyric_stream;
pub use probe::{Probe, media_from_probe, probe};
pub use provider::ScanServiceProvider;
pub use scan::{add_recording, attach_people, media_of_file, refresh_stack, refresh_statistics, relay, scan, title_and_year};
