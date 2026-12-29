//! The wizard's end: remote access as it chose it, and the flag that keeps the wizard open until it is closed.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_accounts::{RUNNING, open, pending};

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct RemoteAccessBody {
    enable_remote_access: Option<bool>,
    enable_automatic_port_mapping: Option<bool>,
}

/// `POST /Startup/RemoteAccess`: sets the network's `EnableRemoteAccess`, as Jellyfin's `SetRemoteAccess` (an omitted one is false).
pub async fn done(Valid(body): Valid<RemoteAccessBody>) -> laravel::Result<NoContent> {
    let mut network = laravel::resolve::<larafin_preferences::Preferences>().await?.section("network").await?;
    network["EnableRemoteAccess"] = body.enable_remote_access.unwrap_or(false).into();
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &network).await?;
    Ok(NoContent)
}

/// `POST /Startup/Complete`: closes the web wizard; anonymous while it runs, then administrators only, as Jellyfin.
pub async fn complete(request: Request) -> laravel::Result<NoContent> {
    if !pending().await? {
        open(&request).await?;
    }
    mark_running(false).await?;
    Ok(NoContent)
}

/// Whether the wizard that created the first account is still open: the `StartupWizardRunning` flag of the system settings.
pub(crate) async fn mark_running(running: bool) -> laravel::Result<()> {
    let mut system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    system[RUNNING] = running.into();
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &system).await
}
