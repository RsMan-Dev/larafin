//! YouTube trailers for the extensions: their tracks, relayed and never kept, and the search for an item's trailer.

mod innertube;
mod search;
mod youtube;
mod ytdlp;
#[cfg(test)]
mod testing;

pub use search::Found;
pub use youtube::{YouTube, valid};
