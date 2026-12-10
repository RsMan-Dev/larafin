//! Quick Connect: a new client shows a code, a signed-in user approves it, the client signs in with its secret.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use laravel::axum::extract::ws::{Message as Frame, WebSocket, WebSocketUpgrade};
use laravel::cache;
use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::ValidRequest;
use serde::{Deserialize, Serialize};

use crate::config::server::Server;
use crate::jellyfin::api::users::{sign_in, SignIn, UserView};
use crate::jellyfin::auth;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::resources::parse_id;
use crate::models::User;
use crate::policies::AdminPolicy;

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
struct Client {
    device_id: String,
    device_name: String,
    app_name: String,
    app_version: String,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
struct Pending {
    code: String,
    client: Client,
    added: i64,
    user: Option<Uuid>,
}

/// What the client gets back while it waits for approval, keys as Jellyfin writes them.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Status {
    device_id: String,
    device_name: String,
    app_name: String,
    app_version: String,
    authenticated: bool,
    secret: String,
    code: String,
    date_added: String,
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

fn result(secret: &str, pending: &Pending) -> Status {
    let client = &pending.client;
    Status {
        device_id: client.device_id.clone(),
        device_name: client.device_name.clone(),
        app_name: client.app_name.clone(),
        app_version: client.app_version.clone(),
        authenticated: pending.user.is_some(),
        secret: secret.to_owned(),
        code: pending.code.clone(),
        date_added: laravel::time::Timestamp::from_second(pending.added).map(|t| t.to_string()).unwrap_or_default(),
    }
}

/// `GET /quick_connect/enabled`
pub async fn enabled() -> laravel::Result<Json<bool>> {
    Ok(Json(available().await?))
}

/// The dashboard's `QuickConnectAvailable`; Jellyfin refuses every Quick Connect step with 401 while it is off.
async fn available() -> laravel::Result<bool> {
    let system = super::dashboard::section("system", laravel::config().section::<Server>()).await?;
    Ok(system["QuickConnectAvailable"].as_bool().unwrap_or(true))
}

async fn active() -> laravel::Result<()> {
    if available().await? { Ok(()) } else { Err(laravel::abort(401)) }
}

/// `POST /quick_connect/initiate`
pub async fn initiate(request: Request) -> laravel::Result<Json<Status>> {
    active().await?;
    let header = request.header("authorization").or(request.header("x-emby-authorization")).unwrap_or_default();
    let field = |name| auth::field(header, name).unwrap_or_default();
    let client = Client { device_id: field("DeviceId"), device_name: field("Device"), app_name: field("Client"), app_version: field("Version") };
    let secret = hex::encode(laravel::str::random(32));
    let code = loop {
        let code = format!("{:06}", u32::from_str_radix(&laravel::str::uuid().simple().to_string()[..8], 16).unwrap_or(0) % 1_000_000);
        if cache::add(&format!("quick-connect:code:{code}"), &secret, 10.minutes()).await? {
            break code;
        }
    };
    let entry = Pending { code, client, added: now(), user: None };
    let out = result(&secret, &entry);
    cache::put(&format!("quick-connect:{secret}"), &entry, 10.minutes()).await?;
    Ok(Json(out))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    secret: String,
}

/// `GET /quick_connect/connect?secret=`: the client polls until a user approves its code.
pub async fn connect(Query(query): Query<Secret>) -> laravel::Result<Json<Status>> {
    active().await?;
    let entry: Pending = cache::get(&format!("quick-connect:{}", query.secret)).await?.or_abort(404)?;
    Ok(Json(result(&query.secret, &entry)))
}

/// Sockets waiting on a secret: approving its code wakes them at once.
static WAITING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>> = LazyLock::new(Default::default);

/// `GET /quick_connect/socket?secret=`: `connect` pushed rather than polled: one `Status` frame once approved, then the socket closes.
pub async fn socket(upgrade: WebSocketUpgrade, Query(query): Query<Secret>) -> laravel::Result<Response> {
    active().await?;
    cache::get::<Pending>(&format!("quick-connect:{}", query.secret)).await?.or_abort(404)?;
    // The upgrade runs outside the application; the socket comes back to a task that keeps the request's context, for the cache.
    let (hand, socket) = tokio::sync::oneshot::channel();
    laravel::task::spawn(async move {
        if let Ok(socket) = socket.await {
            wait(socket, query.secret).await;
        }
    });
    Ok(Response::from_http(upgrade.on_upgrade(move |socket| async move { drop(hand.send(socket)) })))
}

async fn wait(mut socket: WebSocket, secret: String) {
    let bell = WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(secret.clone()).or_default().clone();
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
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&secret);
    drop(socket.send(Frame::Close(None)).await);
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    code: String,
    user_id: Option<String>,
}

/// `POST /quick_connect/authorize?code=`: approves for oneself; an admin may approve for another user.
pub async fn authorize(Authenticated(me): Authenticated<User>, Query(query): Query<Approval>) -> laravel::Result<Json<bool>> {
    active().await?;
    let user = query.user_id.as_deref().map_or(Some(me.id), parse_id).or_abort(400)?;
    if user != me.id {
        me.authorize(AdminPolicy::manage, ()).await?;
    }
    let secret: String = cache::get(&format!("quick-connect:code:{}", query.code)).await?.or_abort(404)?;
    let mut entry: Pending = cache::get(&format!("quick-connect:{secret}")).await?.or_abort(404)?;
    entry.user = Some(user);
    // The code keeps its first expiry, as in Jellyfin: approving it does not extend it.
    cache::put(&format!("quick-connect:{secret}"), &entry, (600 - (now() - entry.added)).max(1).seconds()).await?;
    if let Some(bell) = WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&secret) {
        bell.notify_waiters();
    }
    Ok(Json(true))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct SecretInput {
    secret: String,
}

/// `POST /users/authenticate_with_quick_connect`: signs in once, then the secret is spent.
pub async fn authenticate(server: Section<Server>, input: ValidRequest<SecretInput>) -> laravel::Result<Scoped<UserView, SignIn>> {
    let user = redeem(&input.secret).await?.or_abort(401)?;
    sign_in(&user, input.request(), &server).await
}

/// The enabled user who approved `secret`, once: the secret is then spent.
pub async fn redeem(secret: &str) -> laravel::Result<Option<User>> {
    if !available().await? {
        return Ok(None);
    }
    let key = format!("quick-connect:{secret}");
    // An unapproved secret stays for the client still polling; an approved one is taken once, even by two racing sign-ins.
    let Some(Pending { user: Some(_), .. }) = cache::get::<Pending>(&key).await? else { return Ok(None) };
    let Some(Pending { user: Some(id), code, .. }) = cache::pull::<Pending>(&key).await? else { return Ok(None) };
    let Some(mut user) = User::find(id).await?.filter(|u| !u.is_disabled) else { return Ok(None) };
    cache::forget(&format!("quick-connect:code:{code}")).await?;
    laravel::model::update!(user { last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    crate::jellyfin::auth::forget();
    Ok(Some(user))
}
