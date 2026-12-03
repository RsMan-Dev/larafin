//! `GET /socket`: the WebSocket Jellyfin clients keep open, for keep-alives, the dashboard's live session list and remote control.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use laravel::axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::config::server::Server;
use crate::jellyfin::auth::{hash, token};
use crate::jellyfin::pascal::Pascal;
use crate::models::Device;

/// Open sockets by session (device row) id, with their user.
static OPEN: LazyLock<Mutex<HashMap<i64, (Uuid, UnboundedSender<String>)>>> = LazyLock::new(Default::default);

/// `data` is written in snake_case, like every other response, and goes out in PascalCase.
fn message(kind: &str, data: Value) -> String {
    let data = serde_json::to_value(Pascal(data)).unwrap_or_default();
    json!({ "MessageType": kind, "MessageId": laravel::str::uuid().simple().to_string(), "Data": data }).to_string()
}

/// Sends to one session; false when it has no socket open.
pub fn send(session: i64, kind: &str, data: Value) -> bool {
    OPEN.lock().unwrap().get(&session).is_some_and(|(_, out)| out.send(message(kind, data)).is_ok())
}

/// Sends to every open session of a user.
pub fn send_to_user(user: Uuid, kind: &str, data: Value) {
    let text = message(kind, data);
    OPEN.lock().unwrap().values().filter(|(u, _)| *u == user).for_each(|(_, out)| drop(out.send(text.clone())));
}

pub fn connected(session: i64) -> bool {
    OPEN.lock().unwrap().contains_key(&session)
}

/// `GET /socket?api_key=`: the token may also come in the usual headers.
pub async fn open(server: Section<Server>, upgrade: WebSocketUpgrade, request: Request) -> laravel::Result<Response> {
    let token = token(&request).or_abort(401)?;
    let device = Device::first_where(Device::access_token.eq(hash(&token))).await?.or_abort(401)?;
    // The upgrade runs outside the application; the socket comes back to a task that keeps the request's context, for the database.
    let (hand, socket) = tokio::sync::oneshot::channel();
    let server = (*server).clone();
    laravel::task::spawn(async move {
        if let Ok(socket) = socket.await {
            serve(socket, device, server).await;
        }
    });
    Ok(Response::from_http(upgrade.on_upgrade(move |socket| async move { drop(hand.send(socket)) })))
}

async fn serve(mut socket: WebSocket, device: Device, server: Server) {
    let (out, mut outbox) = unbounded_channel::<String>();
    OPEN.lock().unwrap().insert(device.id, (device.user_id, out.clone()));
    let mut sessions: Option<tokio::task::JoinHandle<()>> = None;
    let _ = socket.send(Message::Text(message("ForceKeepAlive", json!(60)).into())).await;
    loop {
        tokio::select! {
            Some(text) = outbox.recv() => if socket.send(Message::Text(text.into())).await.is_err() { break },
            incoming = socket.recv() => {
                let Some(Ok(Message::Text(text))) = incoming else {
                    if matches!(incoming, Some(Ok(_))) { continue } else { break }
                };
                let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
                match msg["MessageType"].as_str() {
                    Some("KeepAlive") => drop(out.send(message("KeepAlive", Value::Null))),
                    Some("SessionsStart") => {
                        let every = msg["Data"].as_str().and_then(|d| d.split(',').nth(1)?.parse().ok()).unwrap_or(1500u64).max(500);
                        sessions.replace(laravel::task::spawn(push_sessions(device.user_id, out.clone(), every, server.clone()))).map(|t| t.abort());
                    }
                    Some("SessionsStop") => drop(sessions.take().map(|t| t.abort())),
                    _ => {}
                }
            }
        }
    }
    sessions.map(|t| t.abort());
    OPEN.lock().unwrap().remove(&device.id);
}

/// The dashboard's live session list, as `GET /sessions` would answer it.
async fn push_sessions(user: Uuid, out: UnboundedSender<String>, every_ms: u64, server: Server) {
    loop {
        if let Ok(Some(me)) = crate::models::User::find(user).await {
            if let Ok(list) = crate::jellyfin::api::dashboard::session_list(&me, None, &server).await {
                if out.send(message("Sessions", list)).is_err() {
                    return;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(every_ms)).await;
    }
}
