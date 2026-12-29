//! The `jellyfin:export` command.

use laravel::console::{Console, command};

use crate::export::run;

/// Going back to Jellyfin: run it with Jellyfin stopped, then with `--server` once it runs, then stopped again for the reading state.
#[command("jellyfin:export")]
pub(crate) async fn export(
    #[arg(long, help = "Jellyfin's URL: takes back the settings, libraries, collections and playlists through its API, and scans.")]
    server: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    if let Some(server) = server {
        crate::server::run(&server).await?;
        console.line("Done: stop Jellyfin and run jellyfin:export again for the reading state.");
        return Ok(0);
    }
    let counts = run().await?;
    crate::key::grant().await?;
    console.line(format!("{counts:?}"));
    Ok(0)
}
