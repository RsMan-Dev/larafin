//! The remote images of an item from TheMovieDb, The Open Movie Database and TheAudioDB, the external ids it has, and TheMovieDb's image configuration.

mod configuration;
mod download;
mod listing;
mod lookup;
mod pictures;
mod provider;
mod providers;
mod remote_image;
mod routes;
mod tmdb;

pub use configuration::client_configuration;
pub use download::download;
pub use listing::images;
pub use lookup::external_ids;
pub use provider::MetadataServiceProvider;
pub use providers::providers;
