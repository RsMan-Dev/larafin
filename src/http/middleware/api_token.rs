//! The Jellyfin API token a signed-in web session reads the API with: issued on its first page, revoked at logout.

use laravel::prelude::*;
use serde::Serialize;

use crate::jellyfin::api::users::{issue_token, log_sign_in};
use crate::jellyfin::auth::{hash, token};
use crate::models::{Device, User};

const TOKEN: &str = "api_token";

#[derive(Serialize, schemars::JsonSchema)]
pub struct Api {
    token: String,
    user_id: String,
}

pub async fn of(request: &Request) -> laravel::Result<Option<Api>> {
    let Some(user) = request.user::<User>().await? else { return Ok(None) };
    let session = request.session()?;
    // A token whose device was removed (signed out elsewhere, deleted by an admin) is replaced.
    // A page framed over HTTP has no session cookie: the token it sent is its token.
    let kept = match token(request, false).or_else(|| session.get::<String>(TOKEN)) {
        Some(token) if Device::first_where(Device::access_token.eq(hash(&token)) & Device::user_id.eq(user.id)).await?.is_some() => Some(token),
        _ => None,
    };
    let token = match kept {
        Some(token) => token,
        None => {
            let device = format!("larafin-web-{}", laravel::str::random(16));
            let (_, token) = issue_token(&user, &device, "Navigateur", "larafin web", env!("CARGO_PKG_VERSION")).await?;
            log_sign_in(&user, "Navigateur", &request.ip().to_string()).await?;
            session.put(TOKEN, &token);
            token
        }
    };
    Ok(Some(Api { token, user_id: user.id.simple().to_string() }))
}

pub async fn revoke(request: &Request) -> laravel::Result<()> {
    let session = request.session()?;
    if let Some(token) = token(request, false).or_else(|| session.get::<String>(TOKEN)) {
        Device::query().filter(Device::access_token.eq(hash(&token))).delete().await?;
        crate::jellyfin::auth::forget();
        session.forget(TOKEN);
    }
    Ok(())
}
