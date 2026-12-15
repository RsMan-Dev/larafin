use laravel::auth::policy;

use crate::models::User;

pub struct AdminPolicy;

#[policy]
impl AdminPolicy {
    pub fn manage(user: &User) -> bool {
        user.is_admin && !user.is_disabled
    }

    /// Jellyfin's `EnableCollectionManagement` alone: an admin without the flag is refused too.
    pub fn manage_collections(user: &User) -> bool {
        !user.is_disabled && crate::models::policy(user).enable_collection_management
    }

    /// Jellyfin's `EnableUserPreferenceAccess`: password, name, settings, avatar and item data.
    pub fn edit_preferences(user: &User) -> bool {
        Self::manage(user) || crate::models::policy(user).enable_user_preference_access
    }

    pub fn manage_lyrics(user: &User) -> bool {
        Self::manage(user) || crate::models::policy(user).enable_lyric_management
    }

    pub fn manage_subtitles(user: &User) -> bool {
        Self::manage(user) || crate::models::policy(user).enable_subtitle_management
    }

    pub fn live_tv_access(user: &User) -> bool {
        Self::manage(user) || crate::models::policy(user).enable_live_tv_access
    }

    pub fn live_tv_management(user: &User) -> bool {
        Self::manage(user) || crate::models::policy(user).enable_live_tv_management
    }
}
