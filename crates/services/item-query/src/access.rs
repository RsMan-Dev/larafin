//! The item a stream serves, and the playback permission it needs.

use larafin_db::{Item, User};

/// The item a stream serves: one of `user`'s libraries, and only with its playback permission.
pub async fn playable(user: &User, id: laravel::str::Uuid) -> laravel::Result<Item> {
    if !user.policy.as_ref().is_none_or(|p| p.enable_media_playback) {
        return Err(laravel::abort(403));
    }
    let mut item = crate::api_access::find_visible(id, user).await?.ok_or_else(|| laravel::abort(404))?;
    item.load(Item::media).await?;
    Ok(item)
}
