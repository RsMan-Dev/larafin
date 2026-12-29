//! YouTube trailers: the search, the choice of a track, and the yt-dlp program that fetches what YouTube's API does not give.

mod innertube;
mod youtube;
mod ytdlp;

pub use youtube::{Found, Tools, alive, relay, search, tracks, valid};
