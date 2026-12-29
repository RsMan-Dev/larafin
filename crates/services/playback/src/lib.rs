//! services/playback: the media source a client starts from, the file itself, the HLS playlists and segments of it, and
//! the position reports a session sends while it plays.

mod content_type;
mod hls_stream;
mod playback_info;
mod reports;
mod static_stream;
mod versions;
mod watched;

pub use content_type::mime;
pub use hls_stream::{MasterSource, client_query, playlist, segment, segment_number, shaped};
pub use playback_info::{PlaybackInfo, PlaybackInfoBody, StreamChoice, direct_playable, info_for};
pub use reports::{forget_playing, log, playing, resume, store_playing, valid_method};
pub use static_stream::{requested_range, serve};
pub use versions::{Ids, loaded, pick, width};
pub use watched::WATCHED;
