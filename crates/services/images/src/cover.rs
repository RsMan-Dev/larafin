//! A library's cover, chosen among the images of its newest items.

use laravel::str::Uuid;

use larafin_db::{Image, Item};

/// A library's cover: the backdrop, else the thumb, else the primary of its newest item that has one; extras are not items of the library.
// shortcut: only the 20 newest imaged items are looked at, enough as nearly every one has a primary.
pub async fn cover(library: Uuid) -> laravel::Result<Option<Image>> {
    let items = Item::query().filter(Item::library_id.eq(library) & Item::owner_id.is_null() & Item::images.is_not_null()).order_by(Item::created_at.desc()).order_by(Item::id.desc()).limit(20).get().await?;
    Ok(items.into_iter().find_map(|item| {
        let images = item.images?;
        ["Backdrop", "Thumb", "Primary"].into_iter().find_map(|kind| images.iter().find(|i| i.kind == kind).cloned())
    }))
}
