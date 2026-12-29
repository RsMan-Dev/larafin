//! The marker of a request the router answers in process, for an extension's own call: the network's middleware reads it to skip what the call already applied.

mod marker;

pub use marker::InProcess;
