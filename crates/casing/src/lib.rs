//! Rewrites the casing of Jellyfin clients' paths and query keys to the routes and keys of our API.

mod names;
mod request;
mod tree;

pub use names::snake;
pub use request::{ClientQuery, rewrite};
