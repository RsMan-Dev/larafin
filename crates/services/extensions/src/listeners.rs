//! What the extensions are told of what happens elsewhere in the server.

use laravel::event::{Event, listener};
use larafin_accounts::SignedIn;

use crate::EventKind;
use crate::calls::dispatch;

#[listener]
pub async fn tell_of_a_sign_in(event: Event<SignedIn>) {
    dispatch(EventKind::UserSignedIn, Some(event.user), None, &event.client);
}
