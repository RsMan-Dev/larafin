//! `GET /socket`: the WebSocket Jellyfin clients keep open, for keep-alives, the dashboard's live session list and remote control. The open sockets are the `larafin_sockets` registry.

use std::time::Duration;

use laravel::axum::extract::ws::{Message as Frame, WebSocket, WebSocketUpgrade};
use laravel::container::Inject;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use larafin_db::Device;
use larafin_sockets::{Sockets, message};
use larafin_syncplay::SyncPlay;

/// `GET /socket?ApiKey=`: the token may also come in the `Authorization` header (see `larafin_accounts::token`).
pub async fn open(upgrade: WebSocketUpgrade, sockets: Inject<Sockets>, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<Response> {
    let device = match larafin_accounts::device(&request).await {
        Ok(device) => device,
        Err(error) => {
            // The query's keys and whether a header came, never their values: why a client's socket is refused.
            let keys: Vec<&str> = request.uri().query().unwrap_or_default().split('&').filter_map(|kv| kv.split('=').next()).collect();
            tracing::warn!(?keys, authorization = request.header("authorization").is_some(), "socket refused");
            return Err(error);
        }
    };
    // The web client names itself so in the URL (`resources/js/player/remote.ts`).
    let web = request.uri().query().is_some_and(|query| query.split('&').any(|kv| kv == "deviceId=larafin-web"));
    tracing::info!(device = %device.device_id, session = device.id, "socket opened");
    // The upgrade runs outside the application; the socket comes back to a task that keeps the request's context, for the database.
    let (hand, socket) = tokio::sync::oneshot::channel();
    laravel::task::spawn(async move {
        if let Ok(socket) = socket.await {
            serve(socket, device, web, &sockets, &syncplay).await;
        }
    });
    Ok(Response::from_http(upgrade.on_upgrade(move |socket| async move { drop(hand.send(socket)) })))
}

async fn serve(mut socket: WebSocket, device: Device, web: bool, sockets: &Sockets, syncplay: &SyncPlay) {
    let (out, mut outbox) = sockets.open(device.id, device.user_id, web);
    let mut sessions: Option<tokio::task::JoinHandle<()>> = None;
    if let Some(text) = message("ForceKeepAlive", 60) {
        let _ = socket.send(Frame::Text(text.into())).await;
    }
    loop {
        tokio::select! {
            Some(text) = outbox.recv() => if socket.send(Frame::Text(text.into())).await.is_err() { break },
            incoming = socket.recv() => {
                let Some(Ok(Frame::Text(text))) = incoming else {
                    if matches!(incoming, Some(Ok(_))) { continue } else { break }
                };
                let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
                match msg["MessageType"].as_str() {
                    Some("KeepAlive") => drop(message("KeepAlive", ()).map(|text| out.send(text))),
                    Some("SessionsStart") => {
                        let every = msg["Data"].as_str().and_then(|d| d.split(',').nth(1)?.parse().ok()).unwrap_or(1500u64).max(500);
                        if let Some(t) = sessions.replace(laravel::task::spawn(push_sessions(device.user_id, out.clone(), every))) { t.abort() }
                    }
                    Some("SessionsStop") => drop(sessions.take().map(|t| t.abort())),
                    _ => {}
                }
            }
        }
    }
    if let Some(t) = sessions { t.abort() }
    // A reconnection of the same device has replaced this socket: its entry and its group stay.
    if sockets.close(device.id, &out) {
        syncplay.leave(device.id);
    }
}

/// The dashboard's live session list, as `GET /sessions` would answer it.
async fn push_sessions(user: Uuid, out: UnboundedSender<String>, every_ms: u64) {
    loop {
        if let Ok(Some(me)) = larafin_db::User::find(user).await
            && let Ok((view, list)) = larafin_sessions::session_list(&me, None).await
            && let Some(text) = view.scope(|| message("Sessions", list))
            && out.send(text).is_err()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(every_ms)).await;
    }
}
