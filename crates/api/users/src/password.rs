//! Changing a password: a user changes their own with the current one, an admin sets anyone's.

use laravel::hash::PasswordHash;
use laravel::http::NoContent;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_accounts::{UserChoice, device, forget, keep, target, verify};
use larafin_db::{Activity, AdminPolicy, Device, User};

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PasswordChange {
    current_pw: Option<String>,
    new_pw: Option<String>,
    #[serde(default)]
    reset_password: bool,
}

/// `POST /Users/Password?userId=`: a user changes their own password with the current one; an admin sets anyone's.
/// `ResetPassword` clears it. Every other session of the user ends, as Jellyfin's `RevokeUserTokens`.
pub async fn password(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    change_password(me, choice.user_id, input).await
}

/// `POST /Users/{userId}/Password`: the legacy route Jellyfin keeps, the same as `/Users/Password`.
pub async fn password_of(Authenticated(me): Authenticated<User>, Params(id): Params<String>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    change_password(me, Some(id), input).await
}

async fn change_password(me: User, user_id: Option<String>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    let (change, request) = input.into_parts();
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let mut user = target(&me, user_id.as_deref()).await?;
    if !change.reset_password && (!AdminPolicy::manage(&me) || (user_id.is_some() && user.id == me.id)) && !verify(&mut user, &change.current_pw.unwrap_or_default()).await? {
        return Err(laravel::abort(403));
    }
    let new_pw = if change.reset_password { String::new() } else { change.new_pw.unwrap_or_default() };
    if user.is_admin && new_pw.trim().is_empty() {
        return Err(laravel::abort(400));
    }
    set_password(&mut user, &new_pw).await?;
    Activity::log("UserPasswordChanged", larafin_server_text::server("UserPasswordChangedWithName", &[&user.name]).await?, None, Some(user.id), None).await?;
    if !change.reset_password {
        let current = device(&request).await?;
        Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null() & Device::id.ne(current.id)).delete().await?;
    }
    forget().await?;
    Ok(NoContent)
}

/// Stores `password` as Jellyfin's `ChangePassword`: an empty one leaves the user without a password.
async fn set_password(user: &mut User, password: &str) -> laravel::Result<()> {
    if password.is_empty() {
        update!(user { password: PasswordHash::from(""), jellyfin_password: Option::<String>::None }).await?;
        forget().await?;
        return Ok(());
    }
    update!(user { password: password }).await?;
    keep(user, password).await
}
