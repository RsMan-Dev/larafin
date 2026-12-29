//! The server's log files, and its restart and stop as the dashboard drives them.

mod logs;
mod shutdown;

pub use logs::{LogFile, entries, folder};
pub use shutdown::{RESTART, stop};
