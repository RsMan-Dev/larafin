//! jellyfin-web's first-run wizard, open without a token until the first account exists.

use laravel::prelude::*;

use larafin_db::User;

pub async fn first_run() -> laravel::Result<bool> {
    Ok(User::query().count().await? == 0)
}

pub const RUNNING: &str = "StartupWizardRunning";

/// True while the web wizard may still be shown: no account yet, or the wizard that created it has not reached its end.
pub async fn pending() -> laravel::Result<bool> {
    Ok(first_run().await? || laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?[RUNNING].as_bool().unwrap_or(false))
}

/// Open until the first account exists, then to administrators only, as Jellyfin's `FirstTimeSetupOrElevated`; true while no account exists.
pub async fn open(request: &Request) -> laravel::Result<bool> {
    if first_run().await? {
        return Ok(true);
    }
    match crate::auth::user_of(request).await? {
        Some(me) if me.is_admin => Ok(false),
        Some(_) => Err(laravel::abort(403)),
        None => Err(laravel::abort(401)),
    }
}
