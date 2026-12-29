use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_db::User;
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_syncplay::{GroupInfo, SyncPlay};

use crate::access::{member, session};
use crate::body::Body;

/// `POST /sync_play/new`: the new group, as Jellyfin answers it.
pub async fn create(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<Json<GroupInfo>> {
    let session = session(&user, input.request(), true).await?;

    let name = input.group_name.as_ref().map(|n| n.trim().to_owned()).unwrap_or_else(|| format!("{}'s group", user.name));
    Ok(Json(syncplay.create(session, &user.name, name)))
}

/// `POST /sync_play/join`
pub async fn join(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, input: ValidRequest<Body>) -> laravel::Result<NoContent> {
    let session = session(&user, input.request(), false).await?;

    syncplay.join(session, &user.name, input.group_id.as_deref().and_then(parse_id).or_abort(400)?);
    Ok(NoContent)
}

/// `POST /sync_play/leave`
pub async fn leave(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<NoContent> {
    syncplay.leave(member(&syncplay, &user, &request).await?);
    Ok(NoContent)
}

/// `GET /sync_play/list`
pub async fn index(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<Json<Vec<GroupInfo>>> {
    session(&user, &request, false).await?;
    Ok(Json(syncplay.list()))
}

/// `GET /sync_play/{id}`
pub async fn show(Authenticated(user): Authenticated<User>, syncplay: Inject<SyncPlay>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<GroupInfo>> {
    session(&user, &request, false).await?;
    Ok(Json(syncplay.find(parse_id(&id).or_abort(404)?).or_abort(404)?))
}
