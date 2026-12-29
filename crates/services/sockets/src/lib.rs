//! The open WebSocket sessions: which session has a socket open, and the way to send each of them a message. It knows ids only, never a device or a user row.

mod envelope;
mod registry;
mod send;
mod syncplay;

#[cfg(test)]
mod fixtures;

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub use envelope::message;
pub use registry::Sockets;

/// Registers `Sockets`, and the `Sender` SyncPlay takes.
pub struct SocketsServiceProvider;

impl ServiceProvider for SocketsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
