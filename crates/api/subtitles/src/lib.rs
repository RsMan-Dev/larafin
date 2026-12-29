//! Subtitles: the ones added by hand and removed again, the HLS wrapper of a text track, and the ones the extensions find for a video.

mod access;
mod playlist;
mod provider;
mod remote;
mod routes;
mod uploads;

pub use playlist::playlist;
pub use provider::SubtitlesServiceProvider;
pub use remote::{download_remote, remote_file, search_remote};
pub use uploads::{destroy, upload};
