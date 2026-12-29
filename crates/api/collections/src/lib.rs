//! The collections (BoxSets) of the Jellyfin API: creating them, changing their members, and listing those that hold an item.

mod members;
mod provider;
mod requests;
mod routes;
mod sets;

pub use members::{add, of_item, remove};
pub use provider::CollectionsServiceProvider;
pub use sets::store;
