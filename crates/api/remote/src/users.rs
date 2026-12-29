use laravel::cache;
use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, Device, User};
use larafin_ids::parse_id;
use larafin_sessions::{SessionUser, key};

use crate::target::target;

/// `POST /sessions/{id}/user/{user_id}`: adds a user to a session `me` may control.
pub async fn add_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let session = target(&me, &session).await?;
    let user = User::find(parse_id(&user).or_abort(404)?).await?.or_abort(404)?;
    if user.id != me.id {
        me.authorize(AdminPolicy::manage, ()).await?;
    }
    if Device::find(session).await?.or_abort(404)?.user_id == user.id {
        return Err(laravel::abort(400));
    }
    let entry = SessionUser { user_id: user.id.simple().to_string(), user_name: user.name };
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != entry.user_id);
    users.push(entry);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(NoContent)
}

/// `DELETE /sessions/{id}/user/{user_id}`
pub async fn remove_user(Authenticated(me): Authenticated<User>, Params((session, user)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let session = target(&me, &session).await?;
    let id = parse_id(&user).or_abort(404)?;
    if Device::find(session).await?.or_abort(404)?.user_id == id {
        return Err(laravel::abort(400));
    }
    let user = id.simple().to_string();
    let mut users: Vec<SessionUser> = cache::get(&key(session, "users")).await?.unwrap_or_default();
    users.retain(|u| u.user_id != user);
    cache::put(&key(session, "users"), users, 1.day()).await?;
    Ok(NoContent)
}
