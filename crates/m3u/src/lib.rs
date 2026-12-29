//! The channels and streams of an M3U playlist, as a tuner lists them.

mod parse;

pub use parse::{TunerChannel, parse_m3u};
