//! Who may delete an item: Jellyfin's `CanDelete`, from the policy of the user and the kind of the item.


use larafin_db::{Item, PlaylistUser, User};

/// Jellyfin's rule: `EnableContentDeletion`, or the item's library listed in `EnableContentDeletionFromFolders`.
fn allowed(user: &User, item: &Item) -> bool {
    let policy = larafin_db::policy(user);
    policy.enable_content_deletion
        || item.library_id.is_some_and(|l| policy.enable_content_deletion_from_folders.iter().any(|f| larafin_ids::parse_id(f) == Some(l)))
}

/// Jellyfin's `CanDelete(user)`: a playlist's owner or an admin; a collection's managers; otherwise [`allowed`].
pub async fn can_delete(user: &User, item: &Item) -> laravel::Result<bool> {
    Ok(match item.kind.as_str() {
        "Playlist" => user.is_admin || PlaylistUser::first_where(PlaylistUser::playlist_id.eq(item.id) & PlaylistUser::user_id.eq(user.id)).await?.is_some_and(|row| row.is_owner),
        "BoxSet" => user.is_admin || larafin_db::policy(user).enable_collection_management,
        _ => allowed(user, item),
    })
}
