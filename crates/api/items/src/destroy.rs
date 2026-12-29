//! `DELETE /Items` and `DELETE /Items/{id}`: the items named are removed, for users whose policy allows their deletion.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Item, User};
use larafin_deletion::{can_delete, remove};
use larafin_playback::Ids;

/// `DELETE /Items?ids=`: 404 for an item the user cannot see, 401 for one they may not delete, as Jellyfin.
pub async fn destroy_many(Authenticated(user): Authenticated<User>, Query(q): Query<Ids>) -> laravel::Result<NoContent> {
    let ids: Vec<Uuid> = larafin_media_source::csv(&q.ids).iter().map(|i| larafin_ids::parse_id(i).or_abort(404)).collect::<laravel::Result<_>>()?;
    let items = Item::query().filter(Item::id.is_in(&ids)).get().await?;
    if items.len() != ids.len() {
        return Err(laravel::abort(404));
    }
    for item in &items {
        larafin_item_query::may_see(&user, item).await?.then_some(()).or_abort(404)?;
        if !can_delete(&user, item).await? {
            return Err(laravel::abort(401));
        }
    }
    for item in items {
        remove(item, true).await?;
    }
    Ok(NoContent)
}

/// `DELETE /Items/{id}`
pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    destroy_many(user, Query(Ids { ids: id })).await
}
