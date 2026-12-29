//! The metadata and image providers a library can turn on, per item type, as Jellyfin's built-in plugins offer them.

mod defaults;
mod kinds;
mod options;
mod provider;
mod routes;

pub use options::available_options;
pub use provider::ProvidersServiceProvider;
