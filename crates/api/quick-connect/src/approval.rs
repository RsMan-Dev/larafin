//! Approving a code, which a signed-in user does, and signing in with the approved secret, which the client does once.

use laravel::cache;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_accounts::{Pending, SignIn, UserView, redeem, sign_in};
use larafin_db::{AdminPolicy, User};
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_scoped::Scoped;

use crate::live::Waiting;
use crate::status::{active, now};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    code: String,
    user_id: Option<String>,
}

/// `POST /quick_connect/authorize?code=`: approves for oneself; an admin may approve for another user.
pub async fn authorize(Authenticated(me): Authenticated<User>, Query(query): Query<Approval>) -> laravel::Result<Json<bool>> {
    active().await?;
    let user = query.user_id.as_deref().map_or(Some(me.id), parse_id).or_abort(400)?;
    if user != me.id {
        me.authorize(AdminPolicy::manage, ()).await?;
    }
    let secret: String = cache::get(&format!("quick-connect:code:{}", query.code)).await?.or_abort(404)?;
    let mut entry: Pending = cache::get(&format!("quick-connect:{secret}")).await?.or_abort(404)?;
    entry.user = Some(user);
    // The code keeps its first expiry, as in Jellyfin: approving it does not extend it.
    cache::put(&format!("quick-connect:{secret}"), &entry, (600 - (now() - entry.added)).max(1).seconds()).await?;
    let waiting = laravel::resolve::<Waiting>().await?;
    if let Some(bell) = waiting.bells.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&secret) {
        bell.notify_waiters();
    }
    Ok(Json(true))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct SecretInput {
    secret: String,
}

/// `POST /users/authenticate_with_quick_connect`: signs in once, then the secret is spent.
pub async fn authenticate(input: ValidRequest<SecretInput>) -> laravel::Result<Scoped<UserView, SignIn>> {
    let user = redeem(&input.secret).await?.or_abort(404)?;
    sign_in(&user, input.request()).await
}
