use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_db::User;
use larafin_syncplay::SyncPlay;

use crate::access::member;
use crate::body::Body;

pub async fn repeat_mode(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;

    let mode = input.mode.clone().filter(|m| ["RepeatOne", "RepeatAll", "RepeatNone"].contains(&m.as_str())).or_abort(400)?;
    syncplay.with(session, |g| {
        g.repeat = mode;
        g.queue_changed("RepeatMode");
    });
    Ok(NoContent)
}

pub async fn shuffle_mode(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;

    let shuffle = input.mode.as_deref().filter(|m| ["Shuffle", "Sorted"].contains(m)).or_abort(400)? == "Shuffle";
    syncplay.with(session, |g| g.set_shuffle(shuffle));
    Ok(NoContent)
}
