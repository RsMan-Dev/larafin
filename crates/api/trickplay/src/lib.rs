//! The seek thumbnails of a video that `GenerateTrickplay` made: the playlist that lists their tiles, and each tile image.

mod provider;
mod routes;
mod trickplay;

pub use provider::TrickplayServiceProvider;
pub use trickplay::{playlist, tile};
