use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::User;
use larafin_syncplay::{Group, SyncPlay};

/// The caller's session, if its policy lets it use SyncPlay; `create` asks for the right to make groups.
pub(crate) async fn session(user: &User, request: &Request, create: bool) -> laravel::Result<i64> {
    let access = larafin_db::policy(user).sync_play_access;
    if access == "None" || (create && access != "CreateAndJoinGroups") {
        return Err(laravel::abort(403));
    }
    Ok(larafin_accounts::session(request).await?.id)
}

/// The caller's session while it is in a group: Jellyfin's `SyncPlayIsInGroup`, else 403.
pub(crate) async fn member(syncplay: &SyncPlay, user: &User, request: &Request) -> laravel::Result<i64> {
    let session = session(user, request, false).await?;
    syncplay.is_member(session).then_some(session).or_abort(403)
}

/// Applies `change` to the caller's group.
pub(crate) async fn act(syncplay: &SyncPlay, user: &User, request: &Request, change: impl FnOnce(&mut Group)) -> laravel::Result<NoContent> {
    syncplay.with(member(syncplay, user, request).await?, change);
    Ok(NoContent)
}
