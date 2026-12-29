//! The client's side of Quick Connect: it asks for a code, then polls until a user approves it.

use laravel::cache;
use laravel::prelude::*;

use larafin_accounts::{Client, Pending};
use larafin_json::Json;

use crate::status::{Secret, Status, active, now, result};

/// `POST /quick_connect/initiate`
pub async fn initiate(request: Request) -> laravel::Result<Json<Status>> {
    active().await?;
    let header = request.header("authorization").or(request.header("x-emby-authorization")).unwrap_or_default();
    let field = |name| larafin_accounts::field(header, name).unwrap_or_default();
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

/// `GET /quick_connect/connect?secret=`: the client polls until a user approves its code.
pub async fn connect(Query(query): Query<Secret>) -> laravel::Result<Json<Status>> {
    active().await?;
    let entry: Pending = cache::get(&format!("quick-connect:{}", query.secret)).await?.or_abort(404)?;
    Ok(Json(result(&query.secret, &entry)))
}
