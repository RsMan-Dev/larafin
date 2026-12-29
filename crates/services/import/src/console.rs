//! The `jellyfin:import` command.

use std::path::Path;

use laravel::console::{Console, command};
use laravel::db;
use larafin_settings::Jellyfin;

use crate::run::run;

#[command("jellyfin:import")]
pub(crate) async fn import(
    #[arg(long, help = "Replace the users and reading state already imported.")]
    fresh: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    if !fresh && db::table("users").exists().await? {
        console.error("Users already exist; pass --fresh to replace them.");
        return Ok(1);
    }
    let config = laravel::config();
    let jellyfin = config.section::<Jellyfin>();
    let settings = if jellyfin.settings_dir.is_empty() { Path::new(&jellyfin.config_dir).join("config") } else { jellyfin.settings_dir.clone().into() };
    let counts = run(Path::new(&jellyfin.config_dir), &settings).await?;
    console.line(format!("{counts:?}"));
    // The clients know the server by Jellyfin's ServerId: a new one makes them sign in again.
    if let Some(id) = larafin_settings::jellyfin_id(Path::new(&jellyfin.config_dir))
        && id != larafin_settings::server_id()
    {
        larafin_settings::keep_id(&id)?;
        console.line(format!("ServerId kept from Jellyfin: {id}. If SERVER_ID is set in the environment or .env, set it to this value."));
    }
    Ok(0)
}
