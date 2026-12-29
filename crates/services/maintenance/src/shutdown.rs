//! Restart and stop of the server, as the dashboard asks for them.

use std::sync::atomic::AtomicBool;

use laravel::prelude::*;
use laravel::process::Process;

/// Set by `POST /System/Restart`: `main` starts the binary again once the server has stopped.
// A static: `main` reads it after the application has stopped, when no container is left to ask.
pub static RESTART: AtomicBool = AtomicBool::new(false);

/// The server stops as on SIGTERM, letting requests in progress (this one included) finish.
pub fn stop() -> laravel::Result<StatusCode> {
    let pid = std::process::id().to_string();
    laravel::task::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let _ = Process::new(["kill", "-TERM", pid.as_str()]).run().await;
    });
    Ok(StatusCode::NO_CONTENT)
}
