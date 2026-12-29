//! api/quick-connect: a new client shows a code, a signed-in user approves it, and the client signs in with its secret.

mod approval;
mod initiate;
mod live;
mod provider;
mod routes;
mod status;

pub use approval::{authenticate, authorize};
pub use initiate::{connect, initiate};
pub use live::socket;
pub use provider::QuickConnectServiceProvider;
pub use status::enabled;
