//! SyncPlay: the service that keeps the groups which watch one queue together, in memory as Jellyfin keeps them. Every change goes to the members through the `Sender` the application's sockets implement.

mod clock;
mod group;
mod messages;
mod queue;
mod registry;

#[cfg(test)]
mod fixtures;

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub use group::{Group, GroupInfo};
pub use messages::Sender;
pub use queue::Entry;
pub use registry::SyncPlay;

/// Registers `SyncPlay`; its `Sender` comes from another crate or the application.
pub struct SyncPlayServiceProvider;

impl ServiceProvider for SyncPlayServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
