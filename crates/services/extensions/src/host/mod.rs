//! The WebAssembly side: one engine, one fresh instance per call (no state lives between calls but
//! the extension's store), a wall-clock budget per call, and the host functions of `wit/extension.wit`.

mod engine;
mod instance;
mod middleware;
mod offers;
mod state;

pub(crate) use instance::Budget;
pub use instance::Server;
pub use middleware::{UnlessInProcess, in_process_marks, route_in_process};
pub use state::{Caller, Pace, Port, Texts};
pub(crate) use offers::{language, replace_segments};
