//! Quick Connect: a new client shows a code, a signed-in user approves it, the client signs in with its secret.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::users::sign_in;
use crate::jellyfin::auth;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::parse_id;
use crate::models::User;

/// A code stays valid this long, as in Jellyfin.
const LIFETIME_SECONDS: i64 = 600;

struct Pending {
    code: String,
    client: Value,
    added: i64,
    user: Option<Uuid>,
}

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

fn result(secret: &str, pending: &Pending) -> Value {
    let mut out = pending.client.clone();
    out["authenticated"] = json!(pending.user.is_some());
    out["secret"] = json!(secret);
    out["code"] = json!(pending.code);
    out["date_added"] = json!(laravel::time::Timestamp::from_second(pending.added).map(|t| t.to_string()).unwrap_or_default());
    out
}

/// `GET /quick_connect/enabled`
pub async fn enabled() -> Json<bool> {
    Json(true)
}

/// `POST /quick_connect/initiate`
pub async fn initiate(request: Request) -> Json<Pascal<Value>> {
    let header = request.header("authorization").or(request.header("x-emby-authorization")).unwrap_or_default();
    let field = |name| auth::field(header, name).unwrap_or_default();
    let client = json!({ "device_id": field("DeviceId"), "device_name": field("Device"), "app_name": field("Client"), "app_version": field("Version") });
    let mut pending = PENDING.lock().unwrap();
    pending.retain(|_, p| now() - p.added < LIFETIME_SECONDS);
    let code = loop {
        let code = format!("{:06}", u32::from_str_radix(&laravel::str::uuid().simple().to_string()[..8], 16).unwrap_or(0) % 1_000_000);
        if !pending.values().any(|p| p.code == code) {
            break code;
        }
    };
    let secret = hex::encode(laravel::str::random(32));
    let entry = Pending { code, client, added: now(), user: None };
    let out = result(&secret, &entry);
    pending.insert(secret, entry);
    Json(Pascal(out))
}

#[laravel::query]
pub struct Secret {
    secret: String,
}

/// `GET /quick_connect/connect?secret=`: the client polls until a user approves its code.
pub async fn connect(Query(query): Query<Secret>) -> laravel::Result<Json<Pascal<Value>>> {
    let pending = PENDING.lock().unwrap();
    let entry = pending.get(&query.secret).filter(|p| now() - p.added < LIFETIME_SECONDS).or_abort(404)?;
    Ok(Json(Pascal(result(&query.secret, entry))))
}

#[laravel::query]
pub struct Approval {
    code: String,
    user_id: Option<String>,
}

/// `POST /quick_connect/authorize?code=`: approves for oneself; an admin may approve for another user.
pub async fn authorize(Authenticated(me): Authenticated<User>, Query(query): Query<Approval>) -> laravel::Result<Json<bool>> {
    let user = query.user_id.as_deref().and_then(parse_id).unwrap_or(me.id);
    if user != me.id && !me.is_admin {
        return Err(laravel::abort(403));
    }
    let mut pending = PENDING.lock().unwrap();
    let entry = pending.values_mut().find(|p| p.code == query.code && now() - p.added < LIFETIME_SECONDS).or_abort(404)?;
    entry.user = Some(user);
    Ok(Json(true))
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct SecretInput {
    secret: String,
}

/// `POST /users/authenticate_with_quick_connect`: signs in once, then the secret is spent.
pub async fn authenticate(server: Section<Server>, request: Request) -> laravel::Result<Json<Pascal<Value>>> {
    let input: SecretInput = request.parse()?;
    let approved = PENDING.lock().unwrap().get(&input.secret).filter(|p| now() - p.added < LIFETIME_SECONDS).and_then(|p| p.user);
    let mut user = User::find(approved.or_abort(401)?).await?.filter(|u| !u.is_disabled).or_abort(401)?;
    PENDING.lock().unwrap().remove(&input.secret);
    laravel::model::update!(user { last_login_at: laravel::now() }).await?;
    sign_in(&user, &request, &server).await
}
