//! UDP auto-discovery on port 7359 (Jellyfin's `AutoDiscoveryHost`): a client asks where the server is, the server answers with its address.
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::prelude::*;
use serde::Serialize;
use tokio::net::UdpSocket;

use crate::config::server::Server;
use crate::jellyfin::api::system::public_info_of;

const PORT: u16 = 7359;
const QUESTION: &str = "who is jellyfinserver?";
static STARTED: AtomicBool = AtomicBool::new(false);

/// What a client needs to reach the server, sent as Jellyfin's `ServerDiscoveryInfo`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DiscoveryInfo {
    pub address: String,
    pub id: String,
    pub name: String,
    pub endpoint_address: Option<String>,
}

/// The answer to `message` (ASCII case ignored, like Jellyfin), or `None` when it is not the question.
pub fn reply(message: &[u8], info: &DiscoveryInfo) -> Option<Vec<u8>> {
    if !String::from_utf8_lossy(message).to_ascii_lowercase().contains(QUESTION) {
        return None;
    }
    serde_json::to_vec(info).ok()
}

/// The first tick of the server starts listening; a busy port is logged, not fatal.
pub async fn start() -> laravel::Result<()> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let socket = match UdpSocket::bind(("0.0.0.0", PORT)).await {
        Ok(socket) => socket,
        Err(error) => {
            tracing::error!(%error, port = PORT, "auto-discovery not listening");
            return Ok(());
        }
    };
    let public = public_info_of(&laravel::config().section::<Server>(), false);
    let info = DiscoveryInfo { address: public.local_address, id: public.id, name: public.server_name, endpoint_address: None };
    laravel::task::spawn(async move {
        let mut buffer = [0; 1024];
        loop {
            match socket.recv_from(&mut buffer).await {
                Ok((length, peer)) => {
                    if let Some(answer) = reply(&buffer[..length], &info) {
                        if let Err(error) = socket.send_to(&answer, peer).await {
                            tracing::error!(%error, "auto-discovery answer not sent");
                        }
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "auto-discovery receive failed");
                    // A failing socket keeps failing: pause instead of spinning a core.
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
        }
    });
    Ok(())
}
