//! InstantMix from a track, album, artist, playlist or genre, and the lyrics of a track.

mod files;
mod instant_mix;
mod lrc;
mod lyrics;
mod mix;
mod provider;
mod routes;

pub use instant_mix::{by_id, by_playlist, by_query, genre, genre_by_query};
pub use lyrics::{destroy, lyrics, no_provider, remote_lyrics, store};
pub use provider::MusicServiceProvider;
