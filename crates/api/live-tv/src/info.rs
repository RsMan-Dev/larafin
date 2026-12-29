//! The Live TV service the dashboard and the clients read: one service, enabled once a tuner exists.

use laravel::prelude::*;
use serde::Serialize;

use larafin_db::{AdminPolicy, TunerHost, User};
use larafin_json::Json;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Service {
    name: &'static str,
    status: &'static str,
    has_update_available: bool,
    is_visible: bool,
    tuners: [String; 0],
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LiveTvInfo {
    services: Vec<Service>,
    is_enabled: bool,
    enabled_users: Vec<String>,
}

/// `GET /live_tv/info`: one service, enabled once a tuner exists, and the users whose policy allows live TV.
pub async fn info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<LiveTvInfo>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // LiveTvManager.cs:1204-1224: one built-in service, always enabled; a user is listed once a tuner exists.
    let tuners = TunerHost::query().count().await? > 0;
    let enabled_users = User::query().get().await?.iter().filter(|u| tuners && larafin_db::policy(u).enable_live_tv_access).map(|u| u.id.simple().to_string()).collect();
    let service = Service { name: "Emby", status: "Ok", has_update_available: false, is_visible: false, tuners: [] };
    Ok(Json(LiveTvInfo { services: vec![service], is_enabled: true, enabled_users }))
}
