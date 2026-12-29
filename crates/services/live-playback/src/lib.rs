//! services/live-playback: the HLS playlists and segments a player reads, live channels first and the files of the library otherwise.

mod live_hls;

pub use live_hls::{playlist, segment};
