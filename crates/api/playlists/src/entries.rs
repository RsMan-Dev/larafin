//! The entries of a playlist in their order: reading and renumbering them, and inserting items among them.

use laravel::db;
use laravel::model::{row, update};
use laravel::str::Uuid;

use larafin_db::{Item, PlaylistEntry, User};

pub(crate) async fn ordered(list: &Item) -> laravel::Result<Vec<PlaylistEntry>> {
    PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).order_by(PlaylistEntry::position).get().await
}

/// Writes positions 0..n for entries in order, touching only those that changed.
pub(crate) async fn store_order(entries: Vec<PlaylistEntry>) -> laravel::Result<()> {
    for (position, mut entry) in entries.into_iter().enumerate() {
        if entry.position != position as i32 {
            update!(entry { position: position as i32 }).await?;
        }
    }
    Ok(())
}

/// Inserts items in order at `position` (the end when absent, the head below 0), skipping ids that are not items the
/// user may see; duplicates are kept.
pub(crate) async fn append(user: &User, list: &Item, ids: Vec<Uuid>, position: Option<i32>) -> laravel::Result<()> {
    let known: Vec<Uuid> = Item::query().filter(Item::id.is_in(&ids) & larafin_item_query::api_access::visible(user).await?).pluck(Item::id).await?;
    let ids: Vec<Uuid> = ids.into_iter().filter(|id| known.contains(id)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    // Two additions at once would otherwise read the same length and share positions.
    db::transaction(async |_| {
        let len = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).count().await? as i32;
        let at = position.map_or(len, |p| p.clamp(0, len));
        PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id) & PlaylistEntry::position.ge(at)).increment(PlaylistEntry::position, ids.len() as i32).await?;
        let rows = ids.iter().enumerate().map(|(offset, id)| row!(PlaylistEntry { playlist_id: list.id, item_id: *id, position: at + offset as i32 }));
        PlaylistEntry::insert(rows).await?;
        Item::refresh_members(vec![list.id]).await?;
        Item::reindex_after_commit(ids).await?;
        Ok(())
    })
    .await
}

/// Entries whose item the user may see: a playlist shared or open does not open its items' libraries.
pub(crate) async fn shown(user: &User) -> laravel::Result<laravel::db::Condition> {
    Ok(PlaylistEntry::item_id.is_in(Item::query().filter(larafin_item_query::api_access::visible(user).await?).select_column(Item::id)))
}
