//! The server's preferences: the sections the dashboard saves, read over Jellyfin's defaults and written to the local disk.

mod defaults;
mod event;
mod provider;
mod read;
mod service;
mod typed;

#[cfg(test)]
mod testing;

pub use defaults::{defaults, sent};
pub use event::PreferencesSaved;
pub use provider::PreferencesServiceProvider;
pub use read::{cors_hosts, file, known_proxies, saved};
pub use service::Preferences;
pub use typed::typed;
