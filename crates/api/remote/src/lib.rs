//! Remote control: commands sent to another session through its socket, and what a session reports of itself.

mod commands;
mod display;
mod general;
mod inactive;
mod playing;
mod provider;
mod report;
mod routes;
mod target;
mod users;

pub use display::{message, viewing};
pub use general::{general, named};
pub use inactive::stop_inactive;
pub use playing::{play, playstate};
pub use provider::RemoteServiceProvider;
pub use report::{capabilities, full_capabilities, now_viewing};
pub use users::{add_user, remove_user};
