//! The dashboard's API: the server's settings, its sessions and devices, its storage, its activity log and its API keys.

mod activity;
mod auth;
mod config;
mod devices;
mod provider;
mod routes;
mod sessions;
mod storage;

pub use activity::activity;
pub use auth::{api_key_destroy, api_key_store, api_keys, auth_providers, reset_providers};
pub use config::{branding, encoding, live_tv, metadata, metadata_options, network, show, show_named, update, update_branding, update_encoding, update_live_tv, update_metadata, update_named, update_network, update_web_theme, update_xbmc_metadata, web_theme_section, xbmc_metadata};
pub use devices::{device_destroy, device_index, device_info, device_options, device_options_update};
pub use provider::DashboardServiceProvider;
pub use sessions::sessions;
pub use storage::{physical_paths, storage_info};
