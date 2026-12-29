//! services/lyrics: the lyrics of a track, written beside it or on the local disk, and listed as its Lyric stream.

mod lyrics;

pub use lyrics::{save_lyrics, saves_with_media, sync_stream, text_of};
