//! `Json` answers JSON, or MessagePack when the client asks for it, with the same shape either way.

mod json;

pub use json::{BINARY, Json, binary, msgpack, negotiate};
