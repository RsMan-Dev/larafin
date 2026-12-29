use laravel::cache;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, Device, User};
use larafin_sessions::{SessionUser, key};

/// The session's device row, if `me` may control it: its own, else an admin or a user allowed to control others.
pub(crate) async fn target(me: &User, session: &str) -> laravel::Result<i64> {
    let device = Device::find(session.parse::<i64>().ok().or_abort(404)?).await?.or_abort(404)?;
    let mut allowed = device.user_id == me.id || AdminPolicy::manage(me) || larafin_db::policy(me).enable_remote_control_of_other_users;
    if !allowed {
        // SessionInfo.ContainsUser: a user added to the session may drive it too.
        let added: Vec<SessionUser> = cache::get(&key(device.id, "users")).await?.unwrap_or_default();
        allowed = added.iter().any(|u| u.user_id == me.id.simple().to_string());
    }
    allowed.then_some(device.id).or_abort(403)
}
