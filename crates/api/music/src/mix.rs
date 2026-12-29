use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Genre, Item, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;

pub(crate) async fn of_item(user: &User, server_id: &str, item: Item, limit: u64, shape: Shape) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    // Jellyfin answers an empty mix for any other kind, such as a film, not a 404.
    if !["Audio", "MusicAlbum", "MusicArtist", "Playlist"].contains(&item.kind.as_str()) {
        let view = larafin_item_resources::view(&mut [], user, server_id, shape).await?;
        return Ok(Scoped(view, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None }));
    }
    let genres = genres_of(item.id).await?;
    let head = (item.kind == "Audio").then_some(item);
    mix(user, server_id, head, genres, limit, shape).await
}

/// The genres an item carries, as Jellyfin mixes by the item's own genre list.
async fn genres_of(id: Uuid) -> laravel::Result<Vec<Uuid>> {
    let items = Item::query().with(Item::genres).filter(Item::id.eq(id)).get().await?;
    let mut ids: Vec<Uuid> = items.iter().flat_map(|t| t.genres.try_loaded().into_iter().flatten().map(|g| g.id)).collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Random tracks sharing one of `genres`; a track `head` comes first and counts towards `limit`.
pub(crate) async fn mix(user: &User, server_id: &str, head: Option<Item>, genres: Vec<Uuid>, limit: u64, shape: Shape) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    // Jellyfin draws up to 200 random tracks; the total counts them all, the page takes `limit` of them.
    let head_id = head.as_ref().map(|h| h.id);
    let found = Item::query().filter(Item::kind.eq("Audio") & Item::genres.exists_where(Genre::id.is_in(&genres)) & larafin_item_query::api_access::visible(user).await?).order_by(db::random()).limit(200).get().await?;
    let mut all: Vec<Item> = head.into_iter().chain(found.into_iter().filter(|i| Some(i.id) != head_id)).collect();
    let total_record_count = all.len() as u64;
    all.truncate(limit as usize);
    let mut items = all;
    let view = larafin_item_resources::view(&mut items, user, server_id, shape).await?;
    Ok(Scoped(view, Page { items: items.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}
