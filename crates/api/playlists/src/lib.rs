//! The playlists of the Jellyfin API: their lists and entries, the folders they take their items from, and who they are shared with.

mod access;
mod contents;
mod entries;
mod items;
mod lists;
mod provider;
mod requests;
mod responses;
mod routes;
mod sharing;

pub use items::{add, entries, expand, move_item, of_item, remove};
pub use lists::{show, store, update};
pub use provider::PlaylistsServiceProvider;
pub use sharing::{share_with, unshare, user, users};
