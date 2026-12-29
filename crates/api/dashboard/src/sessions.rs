//! The sessions: each device signed in, and what it plays, as `GET /Sessions` lists them.

use laravel::prelude::*;

use larafin_db::{AdminPolicy, User};
use larafin_item_resources::ItemView;
use larafin_scoped::Scoped;
use larafin_sessions::{Session, all_sessions, session_list};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    active_within_seconds: Option<i64>,
    pub(crate) id: Option<String>,
    device_id: Option<String>,
    controllable_by_user_id: Option<String>,
}

/// `GET /Sessions?deviceId=`: one session per signed-in device; we keep no playback state for remote control.
pub async fn sessions(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<Scoped<ItemView, Vec<Session>>> {
    let controlled = q.controllable_by_user_id.filter(|id| !id.is_empty());
    let (view, mut list) = match controlled {
        Some(_) => all_sessions(&me, q.active_within_seconds).await?,
        None => session_list(&me, q.active_within_seconds).await?,
    };
    if let Some(device) = q.device_id {
        list.retain(|s| s.device_id.eq_ignore_ascii_case(&device));
    }
    if let Some(controlled) = controlled {
        // SessionManager.GetSessions: the sessions the caller can drive, of anyone when it may control others.
        if User::find(larafin_ids::parse_id(&controlled).or_abort(404)?).await?.is_none() {
            return Ok(Scoped(view, Vec::<Session>::new()));
        }
        let policy = larafin_db::policy(&me);
        let (others, mine, admin) = (policy.enable_remote_control_of_other_users, me.id.simple().to_string(), AdminPolicy::manage(&me));
        list.retain(|s| s.supports_remote_control
            && (others || s.user_id == mine || s.additional_users.iter().any(|u| u.user_id == mine))
            && (admin || policy.enable_all_devices || policy.enabled_devices.iter().any(|d| d.eq_ignore_ascii_case(&s.device_id))));
    }
    Ok(Scoped(view, list))
}
