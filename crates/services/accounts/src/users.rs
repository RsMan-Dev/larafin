//! Which user a request acts on: the caller, or the one it names when the caller may manage users.

use laravel::prelude::*;

use larafin_db::{AdminPolicy, User};

#[laravel::query]
#[derive(schemars::JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserChoice {
    pub user_id: Option<String>,
}

impl UserChoice {
    /// The user `?userId=` names, as Jellyfin's `GetUserId`: the caller when absent, anyone for an admin, else 403.
    pub async fn user(&self, me: User) -> laravel::Result<User> {
        if self.user_id.is_none() {
            return Ok(me);
        }
        target(&me, self.user_id.as_deref()).await
    }
}

/// The user a request targets: `userId` (or the path id) when admin or oneself, else 403.
pub async fn target(me: &User, id: Option<&str>) -> laravel::Result<User> {
    let id = id.map_or(Some(me.id), larafin_ids::parse_id).or_abort(404)?;
    if id == me.id {
        return Ok(me.clone());
    }
    me.authorize(AdminPolicy::manage, ()).await?;
    User::find(id).await?.or_abort(404)
}
