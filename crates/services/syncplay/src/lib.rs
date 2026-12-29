//! SyncPlay: the groups that watch one queue together, kept in memory as Jellyfin keeps them. Every change goes to the members through the `Sender` the application installs.

mod clock;
mod group;
mod messages;
mod queue;
mod registry;

#[cfg(test)]
mod fixtures;

pub use group::{Group, GroupInfo};
pub use messages::{Sender, install};
pub use queue::Entry;
pub use registry::{create, find, is_member, join, leave, list, with};
