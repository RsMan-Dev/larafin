//! Small Jellyfin routes: years, ancestors, downloads, special features and local trailers, the legacy playing reports, the clock and client logs.

mod client;
mod download;
mod filters;
mod folders;
mod owned_extras;
mod playing;
mod provider;
mod routes;
mod suggestions;
mod theme;

pub use client::{client_log, utc_time};
pub use download::{download, file};
pub use filters::filters2;
pub use folders::{ancestors, grouping_options, root};
pub use owned_extras::{local_trailers, local_trailers_for_user, special_features, special_features_for_user};
pub use playing::{playing_progress, playing_start, playing_stopped};
pub use provider::ExtrasServiceProvider;
pub use suggestions::suggestions;
pub use theme::{theme_songs, theme_videos};
