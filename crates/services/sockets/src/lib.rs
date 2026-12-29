//! The open WebSocket sessions: which session has a socket open, and the way to send each of them a message. It knows ids only, never a device or a user row.

mod envelope;
mod registry;
mod send;
mod syncplay;

#[cfg(test)]
mod fixtures;

pub use envelope::message;
pub use registry::Sockets;
