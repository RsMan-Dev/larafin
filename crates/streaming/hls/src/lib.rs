//! Video and audio as HLS: the playlists, the segments made on request by ffmpeg, the subtitles and the live runs that the
//! players and the other crates reach through these exports.

mod args;
mod audio;
mod cues;
mod hardware;
mod hls;
mod job;
mod live;
mod master;
mod provider;
mod segment;
mod speed;
mod subtitles;
mod translate;

pub use audio::{Options, audio_segment, encode_audio};
pub use hls::{Output, indexed, keyframes, playlist, text};
pub use job::{Owner, active, encoding_behind, stop, touch};
pub use master::master_playlist;
pub use provider::HlsServiceProvider;
pub use segment::{progressive, response, segment};
pub use subtitles::{Gone, subtitles, track};
