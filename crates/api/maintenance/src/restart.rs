//! Restart and shutdown: the server tells its clients, then stops; the restart starts the binary again once it has stopped.

use std::sync::atomic::Ordering;

use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, User};
use larafin_maintenance::{RESTART, stop};
use larafin_sockets::Sockets;

/// Whether the server is stopping to restart, which `main` reads once the server has stopped.
pub fn restarting() -> bool {
    RESTART.load(Ordering::SeqCst)
}

/// `POST /System/Restart`
pub async fn restart(Authenticated(me): Authenticated<User>, sockets: Inject<Sockets>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    sockets.send_all("ServerRestarting", ());
    RESTART.store(true, Ordering::SeqCst);
    stop()?;
    Ok(NoContent)
}

/// `POST /System/Shutdown`
pub async fn shutdown(Authenticated(me): Authenticated<User>, sockets: Inject<Sockets>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    sockets.send_all("ServerShuttingDown", ());
    stop()?;
    Ok(NoContent)
}
