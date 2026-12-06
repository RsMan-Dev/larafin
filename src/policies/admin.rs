use laravel::auth::policy;
use laravel::str::Uuid;

use crate::jellyfin::resources;
use crate::models::User;

pub struct AdminPolicy;

#[policy]
impl AdminPolicy {
    pub fn manage(user: &User) -> bool {
        user.is_admin && !user.is_disabled
    }

    pub fn manage_collections(user: &User) -> bool {
        Self::manage(user)
    }

    pub fn manage_subtitles(user: &User) -> bool {
        Self::manage(user) || resources::policy(user).enable_subtitle_management
    }

    pub fn live_tv_access(user: &User) -> bool {
        Self::manage(user) || resources::policy(user).enable_live_tv_access
    }

    pub fn live_tv_management(user: &User) -> bool {
        Self::manage(user) || resources::policy(user).enable_live_tv_management
    }

    pub fn view_user(user: &User, id: &Uuid) -> bool {
        user.id == *id || Self::manage(user)
    }
}
