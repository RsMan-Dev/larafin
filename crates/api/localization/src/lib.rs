//! api/localization: the cultures, countries, ratings and options Jellyfin's editors choose from.

mod localization;
mod provider;
mod routes;

pub use localization::{countries, cultures, options, parental_ratings};
pub use provider::LocalizationServiceProvider;
