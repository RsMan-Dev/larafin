//! api/password-reset: forgotten passwords, reset with a PIN written to a file on the server.

mod pin;
mod provider;
mod routes;

pub use pin::{redeem, start};
pub use provider::PasswordResetServiceProvider;
