//! `/sync_play/*`: each request acts on the caller's session group; the answer goes out on the sockets.

mod access;
mod body;
mod group;
mod modes;
mod playback;
mod provider;
mod queue;
mod routes;

pub use group::{create, index, join, leave, show};
pub use modes::{repeat_mode, shuffle_mode};
pub use playback::{buffering, ignore_wait, pause, ping, ready, seek, stop, unpause};
pub use provider::SyncPlayApiServiceProvider;
pub use queue::{move_item, next_item, previous_item, queue, remove, set_new_queue, set_playlist_item};
