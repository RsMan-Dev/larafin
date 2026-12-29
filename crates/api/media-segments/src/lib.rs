//! The segments of an item that its extensions detected, such as an intro or the credits, as Jellyfin's `/MediaSegments` lists them.

mod media_segments;
mod provider;
mod routes;

pub use media_segments::index;
pub use provider::MediaSegmentsServiceProvider;
