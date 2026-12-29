//! `GET /quick_connect/socket`: `connect` pushed rather than polled, so the client hears of an approval at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel::axum::extract::ws::{Message as Frame, WebSocket, WebSocketUpgrade};
use laravel::cache;
use laravel::container::singleton;
use laravel::prelude::*;

use larafin_accounts::Pending;

use crate::status::{Secret, active, result};

/// Sockets waiting on a secret: approving its code wakes them at once. A service, not a static: the approval and the
/// sockets it wakes belong to the same application, and reach each other through the container.
#[derive(Default)]
pub(crate) struct Waiting {
    pub(crate) bells: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
}

#[singleton]
async fn waiting() -> laravel::Result<Waiting> {
    Ok(Waiting::default())
}

/// `GET /quick_connect/socket?secret=`: `connect` pushed rather than polled: one `Status` frame once approved, then the socket closes.
pub async fn socket(upgrade: WebSocketUpgrade, Query(query): Query<Secret>) -> laravel::Result<Response> {
    active().await?;
    cache::get::<Pending>(&format!("quick-connect:{}", query.secret)).await?.or_abort(404)?;
    let waiting = laravel::resolve::<Waiting>().await?;
    // The upgrade runs outside the application; the socket comes back to a task that keeps the request's context, for the cache.
    let (hand, socket) = tokio::sync::oneshot::channel();
    laravel::task::spawn(async move {
        if let Ok(socket) = socket.await {
            wait(&waiting, socket, query.secret).await;
        }
    });
    Ok(Response::from_http(upgrade.on_upgrade(move |socket| async move { drop(hand.send(socket)) })))
}

async fn wait(waiting: &Waiting, mut socket: WebSocket, secret: String) {
    let bell = waiting.bells.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(secret.clone()).or_default().clone();
    loop {
        // Armed before the cache is read, so an approval in between still rings.
        let rung = bell.notified();
        tokio::pin!(rung);
        rung.as_mut().enable();
        let Ok(Some(entry)) = cache::get::<Pending>(&format!("quick-connect:{secret}")).await else { break };
        if entry.user.is_some() {
            let text = serde_json::to_string(&result(&secret, &entry)).unwrap_or_default();
            drop(socket.send(Frame::Text(text.into())).await);
            break;
        }
        tokio::select! {
            _ = rung => {}
            // Another server process may approve it: look again now and then.
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            frame = socket.recv() => if !matches!(frame, Some(Ok(_))) { break },
        }
    }
    waiting.bells.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&secret);
    drop(socket.send(Frame::Close(None)).await);
}
