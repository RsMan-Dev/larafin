//! UDP auto-discovery: the server answers the question Jellyfin clients broadcast with its address.

mod listener;
mod provider;

pub use listener::{DiscoveryInfo, reply, start};
pub use provider::DiscoveryServiceProvider;
