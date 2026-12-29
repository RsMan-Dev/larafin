use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_db::User;
use larafin_syncplay::{Group, SyncPlay};

use crate::access::{act, member, session};
use crate::body::{Body, BufferBody, PingBody};

pub async fn pause(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::pause).await
}

pub async fn unpause(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::unpause).await
}

pub async fn stop(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    act(&syncplay, &user, &request, Group::stop).await
}

/// `POST /sync_play/ping`: the member's ping sets the delay of the group's next unpause.
pub async fn ping(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<PingBody>) -> laravel::Result<NoContent> {
    let session = session(&user, input.request(), false).await?;
    syncplay.with(session, |g| g.ping(session, input.ping.unwrap_or_default()));
    Ok(NoContent)
}

pub async fn seek(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;

    syncplay.with(session, |g| g.seek(input.position_ticks));
    Ok(NoContent)
}

/// `POST /sync_play/buffering` and `/ready`: a member loading, or done loading, the current item.
pub async fn buffering(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<BufferBody>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    syncplay.with(session, |g| g.buffering(session, input.playlist_item_id.as_deref()));
    Ok(NoContent)
}

pub async fn ready(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<BufferBody>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;
    let sent = input.when.as_deref().and_then(|t| t.parse::<laravel::time::Timestamp>().ok()).map(|t| t.as_millisecond());
    let position = input.position_ticks.unwrap_or_default();
    syncplay.with(session, |g| g.ready(session, input.playlist_item_id.as_deref(), sent, position, input.is_playing.unwrap_or_default()));
    Ok(NoContent)
}

pub async fn ignore_wait(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = member(&syncplay, &user, input.request()).await?;

    syncplay.with(session, |g| g.ignore_wait(session, input.ignore_wait));
    Ok(NoContent)
}
