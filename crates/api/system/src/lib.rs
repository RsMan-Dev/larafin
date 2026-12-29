//! The system endpoints: the server's information and branding, the library refresh and updates, the display preferences and the bitrate test.

mod bitrate;
mod branding;
mod display;
mod info;
mod library;
mod provider;
mod routes;

pub use bitrate::bitrate_test;
pub use branding::{branding, css, web_manifest};
pub use display::update_display_preferences;
pub use info::{empty_list, endpoint, health, info, ping, public_info};
pub use library::{media_updated, movies_updated, refresh_libraries, series_updated};
pub use provider::SystemServiceProvider;
