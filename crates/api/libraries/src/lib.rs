//! Library administration as jellyfin-web's dashboard calls it: virtual folders and the folder browser.

mod browser;
mod environment;
mod provider;
mod routes;
mod virtual_folders;

pub use browser::contents;
pub use environment::{default_browser, drives, parent, validate};
pub use provider::LibrariesServiceProvider;
pub use virtual_folders::{add_path, destroy, index, options, remove_path, rename, store, update_path};
