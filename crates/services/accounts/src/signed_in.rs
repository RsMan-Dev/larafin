//! What the rest of the server hears of a sign-in.

use laravel::event::Event;
use laravel::str::Uuid;

/// A user signed in from the app `client`, once the sign-in is logged.
#[derive(Event)]
pub struct SignedIn {
    pub user: Uuid,
    pub client: String,
}
