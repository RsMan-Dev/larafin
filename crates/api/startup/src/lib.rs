//! api/startup: jellyfin-web's first-run wizard, open without a token until the first account exists.

mod configuration;
mod finish;
mod first_user;
mod provider;
mod routes;

pub use configuration::{configuration, update_configuration};
pub use finish::{complete, done};
pub use first_user::{store_user, user};
pub use provider::StartupServiceProvider;
