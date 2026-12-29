//! A write that can cut a user's access: its hook dispatches this before the write, and the application forgets the tokens it cached.

use laravel::event::Event;

/// Dispatched from `User` and `Device` hooks. Its listeners run inside the dispatch, so their errors abort the write.
#[derive(Event)]
pub struct AccountChanging;
