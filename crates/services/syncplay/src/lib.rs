//! SyncPlay: the service that keeps the groups which watch one queue together, in memory as Jellyfin keeps them. Every change goes to the members through the `Sender` the application's sockets implement.

mod clock;
mod group;
mod messages;
mod queue;
mod registry;

#[cfg(test)]
mod fixtures;

pub use group::{Group, GroupInfo};
pub use messages::Sender;
pub use queue::Entry;
pub use registry::SyncPlay;
