use laravel::auth::policy;

use crate::models::User;

pub struct AdminPolicy;

#[policy]
impl AdminPolicy {
    pub fn manage(user: &User) -> bool {
        user.is_admin && !user.is_disabled
    }
}
