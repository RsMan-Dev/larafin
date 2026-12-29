//! Playback: the media source a client starts from, the file itself, and the position reports.

mod legacy;
mod provider;
mod report;
mod routes;
mod sessions;
mod stream;
mod subtitles;

pub use legacy::{legacy_playlist, legacy_segment, live};
pub use provider::PlaybackServiceProvider;
pub use sessions::{ping, progress, start, stopped};
pub use stream::{stop_encoding, stream, stream_as};
pub use subtitles::{subtitles, subtitles_from};
