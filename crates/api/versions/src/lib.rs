//! The files of one movie or episode: merging them into one item, splitting them apart again, and the stacked parts of a file.

mod provider;
mod routes;
mod versions;

pub use provider::VersionsServiceProvider;
pub use versions::{merge, parts, split};
