//! One run per key: a later caller waits for the running one, then finds what it left in the cache.

mod turn;

pub use turn::{Turn, Turns, turn};
