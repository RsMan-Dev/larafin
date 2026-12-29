//! Backups as Jellyfin 10.11 makes them: an archive under `backups/` on the local disk, restored
//! once the server has stopped, before it starts again.

mod archive;
mod provider;
mod restore;
mod routes;
mod target;

pub use archive::{create, index, manifest};
pub use provider::BackupServiceProvider;
pub use target::Target;
pub use restore::{restore, restore_into, restore_pending};
