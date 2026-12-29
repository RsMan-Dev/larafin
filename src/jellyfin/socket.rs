//! `GET /socket`: the WebSocket Jellyfin clients keep open, for keep-alives, the dashboard's live session list and remote control.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use laravel::axum::extract::ws::{Message as Frame, WebSocket, WebSocketUpgrade};
use laravel::prelude::*;
use laravel::container::{Inject, singleton};
use laravel::str::Uuid;
use larafin_syncplay::{Sender, SyncPlay};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::models::Device;

/// One open socket: its user, whether it is larafin's own web client, and the way out.
struct Open {
    user: Uuid,
    web: bool,
    out: UnboundedSender<String>,
}

/// Open sockets by session (device row) id.
type Sockets = Mutex<HashMap<i64, Open>>;
static OPEN: LazyLock<Sockets> = LazyLock::new(Default::default);

/// The envelope of every message; `data` is a struct with PascalCase keys.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Message<T: Serialize> {
    message_type: String,
    message_id: String,
    data: T,
}

fn message(kind: &str, data: impl Serialize) -> String {
    serde_json::to_string(&Message { message_type: kind.to_owned(), message_id: laravel::str::uuid().simple().to_string(), data }).unwrap_or_default()
}

/// Sends to one session; false when it has no socket open.
pub fn send(session: i64, kind: &str, data: impl Serialize) -> bool {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).get(&session).is_some_and(|open| open.out.send(message(kind, data)).is_ok())
}

/// Sends to every open session of a user.
pub fn send_to_user(user: Uuid, kind: &str, data: impl Serialize) {
    let text = message(kind, data);
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).values().filter(|open| open.user == user).for_each(|open| drop(open.out.send(text.clone())));
}

/// Sends to every open session, whoever its user (server-wide notices such as a restart or a library change).
pub fn send_all(kind: &str, data: impl Serialize) {
    let text = message(kind, data);
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).values().for_each(|open| drop(open.out.send(text.clone())));
}

/// Sends a message Jellyfin does not have to larafin's own web clients, those of `user` or all: the Jellyfin apps' SDK fails
/// on a type it does not know, which ends the app.
pub fn send_web(user: Option<Uuid>, kind: &str, data: impl Serialize) {
    let text = message(kind, data);
    let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    open.values().filter(|open| open.web && user.is_none_or(|user| open.user == user)).for_each(|open| drop(open.out.send(text.clone())));
}

/// The open sessions, with their user.
pub fn sessions() -> Vec<(i64, Uuid)> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(id, open)| (*id, open.user)).collect()
}

pub fn connected(session: i64) -> bool {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&session)
}

/// The sockets as SyncPlay's groups send through them: the contract `SyncPlay` takes.
pub struct SyncplaySender;

impl Sender for SyncplaySender {
    fn send(&self, session: i64, kind: &str, body: &serde_json::value::RawValue) {
        send(session, kind, body);
    }

    fn connected(&self, session: i64) -> bool {
        connected(session)
    }
}

#[singleton(as = dyn Sender)]
async fn syncplay_sender() -> laravel::Result<SyncplaySender> {
    Ok(SyncplaySender)
}

/// `GET /socket?ApiKey=`: the token may also come in the `Authorization` header (see `auth::token`).
pub async fn open(upgrade: WebSocketUpgrade, syncplay: Inject<SyncPlay>, request: Request) -> laravel::Result<Response> {
    let device = match crate::jellyfin::auth::device(&request).await {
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
            serve(socket, device, web, &syncplay).await;
        }
    });
    Ok(Response::from_http(upgrade.on_upgrade(move |socket| async move { drop(hand.send(socket)) })))
}

async fn serve(mut socket: WebSocket, device: Device, web: bool, syncplay: &SyncPlay) {
    let (out, mut outbox) = unbounded_channel::<String>();
    OPEN.lock().unwrap_or_else(PoisonError::into_inner).insert(device.id, Open { user: device.user_id, web, out: out.clone() });
    let mut sessions: Option<tokio::task::JoinHandle<()>> = None;
    let _ = socket.send(Frame::Text(message("ForceKeepAlive", 60).into())).await;
    loop {
        tokio::select! {
            Some(text) = outbox.recv() => if socket.send(Frame::Text(text.into())).await.is_err() { break },
            incoming = socket.recv() => {
                let Some(Ok(Frame::Text(text))) = incoming else {
                    if matches!(incoming, Some(Ok(_))) { continue } else { break }
                };
                let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
                match msg["MessageType"].as_str() {
                    Some("KeepAlive") => drop(out.send(message("KeepAlive", ()))),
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
    let left = {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        let same = open.get(&device.id).is_some_and(|known| known.out.same_channel(&out));
        if same {
            open.remove(&device.id);
        }
        same
    };
    if left {
        syncplay.leave(device.id);
    }
}

/// The dashboard's live session list, as `GET /sessions` would answer it.
async fn push_sessions(user: Uuid, out: UnboundedSender<String>, every_ms: u64) {
    loop {
        if let Ok(Some(me)) = crate::models::User::find(user).await
            && let Ok((view, list)) = crate::jellyfin::api::dashboard::session_list(&me, None).await
            && out.send(view.scope(|| message("Sessions", list))).is_err()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(every_ms)).await;
    }
}
