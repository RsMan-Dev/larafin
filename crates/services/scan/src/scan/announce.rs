//! What the open clients and the extensions are told of a scan's changes: the change message, the event, and the relay a worker's changes take to the server.

use laravel::str::Uuid;
use serde::Serialize;

use super::walk::Counts;
use larafin_db::LibraryNotice;
use larafin_sockets::Sockets;

/// Jellyfin's `LibraryChanged` data: lists of item ids, PascalCase as the other models.
#[derive(Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LibraryChanged {
    items_added: Vec<String>,
    items_updated: Vec<String>,
    items_removed: Vec<String>,
    folders_added_to: Vec<String>,
    folders_removed_from: Vec<String>,
    collection_folders: Vec<String>,
    /// Computed by Jellyfin, and always sent: the Android TV app crashes on a message without it. Always false here, since
    /// `announce` sends nothing when the library has no change at all.
    is_empty: bool,
}

/// What the extensions' `library-scanned` event carries: every changed id.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LibraryScanned<'a> {
    library: Uuid,
    added: &'a [Uuid],
    updated: &'a [Uuid],
    removed: &'a [Uuid],
}

/// Sends the changes to every open session; the web client reads only the first 12 added items.
pub(crate) fn announce(sockets: &Sockets, library: Uuid, counts: &Counts) {
    let ids = |list: &[Uuid]| list.iter().map(|id| id.simple().to_string()).collect::<Vec<_>>();
    let change = LibraryChanged {
        items_added: ids(&counts.added_ids[..counts.added_ids.len().min(12)]),
        items_updated: ids(&counts.updated_ids),
        items_removed: ids(&counts.removed_ids),
        // Jellyfin names the folders that changed, so a client reloads that library's views.
        folders_added_to: if counts.added_ids.is_empty() { vec![] } else { ids(&[library]) },
        folders_removed_from: if counts.removed_ids.is_empty() { vec![] } else { ids(&[library]) },
        ..Default::default()
    };
    if change.items_added.is_empty() && change.items_updated.is_empty() && change.items_removed.is_empty() {
        return;
    }
    sockets.send_all("LibraryChanged", change);
}

/// Tells the open sessions and the extensions what the scans changed, then forgets it; ticks on the server only.
pub async fn relay() -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    for notice in LibraryNotice::query().order_by(LibraryNotice::id).get().await? {
        let counts = Counts { added_ids: notice.added.0.clone(), updated_ids: notice.updated.0.clone(), removed_ids: notice.removed.0.clone(), ..Default::default() };
        announce(&sockets, notice.library_id, &counts);
        // The worker that scanned forgot its own memory cache, not the server's.
        larafin_libraries::forget_library_children().await?;
        let changed = LibraryScanned { library: notice.library_id, added: &counts.added_ids, updated: &counts.updated_ids, removed: &counts.removed_ids };
        larafin_extensions::dispatch(larafin_extensions::EventKind::LibraryScanned, None, None, changed);
        use larafin_extensions::EventKind::{ItemAdded, ItemRemoved, ItemUpdated};
        for (kind, ids) in [(ItemAdded, &counts.added_ids), (ItemUpdated, &counts.updated_ids), (ItemRemoved, &counts.removed_ids)] {
            for id in ids {
                larafin_extensions::dispatch(kind, None, Some(*id), notice.library_id);
            }
        }
        LibraryNotice::query().filter(LibraryNotice::id.eq(notice.id)).delete().await?;
    }
    Ok(())
}
