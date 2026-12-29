//! Scheduled tasks: Jellyfin's list. The library scan, trickplay and the guide queue their own jobs; every other task
//! runs as one `RunTask` job (see `task_work`), which keeps its progress and outcome.

mod catalog;
mod extensions;
mod launch;
mod list;
mod periodic;
mod provider;
mod routes;
mod state;
mod triggers;

pub use launch::{run, stop};
pub use list::{index, show};
pub use periodic::{boot, run_due};
pub use provider::TasksServiceProvider;
pub use triggers::{Trigger, due, triggers};
