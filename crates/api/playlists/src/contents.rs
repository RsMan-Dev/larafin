//! What a playlist takes from a folder or a list of ids: the media a folder plays, in Jellyfin's order, as one user sees it.

use std::collections::HashMap;

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Genre, Item, User};
use larafin_metadata::descendants;

/// Tracks in Jellyfin's album order: album artist, album, then sort name.
pub(crate) async fn by_album(tracks: Vec<Item>) -> laravel::Result<Vec<Item>> {
    let albums: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(tracks.iter().filter_map(|t| t.parent_id).collect::<Vec<_>>())).get().await?.into_iter().map(|a| (a.id, a)).collect();
    let key = |t: &Item| {
        let album = t.parent_id.and_then(|p| albums.get(&p));
        let artist = album.and_then(|a| a.album_artist_list.as_deref().or(a.artists.as_deref()).and_then(|v| v.first()).cloned());
        (artist.unwrap_or_default(), album.map(|a| a.name.clone()).unwrap_or_default(), t.sort_name.clone())
    };
    let mut tracks = tracks;
    tracks.sort_by_cached_key(key);
    Ok(tracks)
}

/// The media a folder plays, in Jellyfin's order, that `user` may see; a folder is never its own content.
pub(crate) async fn folder_contents(user: &User, folder: &Item) -> laravel::Result<Vec<Item>> {
    let visible = larafin_item_query::api_access::visible(user).await?;
    let found: Vec<Item> = match folder.kind.as_str() {
        "MusicArtist" => {
            let tracks = Item::query().filter(Item::kind.eq("Audio") & Item::artists.json_contains(folder.name.as_str()) & visible).get().await?;
            return by_album(tracks).await;
        }
        "MusicGenre" => {
            let tracks = Item::query().filter(Item::kind.eq("Audio") & Item::genres.exists_where(Genre::name.eq(folder.name.as_str())) & visible).get().await?;
            return by_album(tracks).await;
        }
        "BoxSet" => {
            let members: Vec<Uuid> = db::table("collection_item").filter(db::col("collection_id").eq(folder.id)).pluck(db::col("item_id")).await?;
            let mut roots = descendants(members.clone()).await?;
            roots.extend(members);
            Item::query().filter(Item::id.is_in(roots) & visible).get().await?
        }
        _ => Item::query().filter(Item::id.is_in(descendants(vec![folder.id]).await?) & visible).get().await?,
    };
    let mut media: Vec<Item> = found.into_iter().filter(|i| matches!(i.media_type(), "Audio" | "Video")).collect();
    media.sort_by(|a, b| (a.parent_index_number, a.index_number, &a.sort_name, a.id).cmp(&(b.parent_index_number, b.index_number, &b.sort_name, b.id)));
    Ok(media)
}

/// What a playlist takes for these ids, in order: a folder gives its contents, anything else itself; only what `user` sees.
pub(crate) async fn playable_contents(user: &User, ids: Vec<Uuid>) -> laravel::Result<Vec<Uuid>> {
    let items: Vec<Item> = Item::query().filter(Item::id.is_in(&ids) & larafin_item_query::api_access::visible(user).await?).get().await?;
    let mut out = Vec::new();
    for id in ids {
        let Some(item) = items.iter().find(|i| i.id == id) else { continue };
        if item.leaf() {
            out.push(id);
        } else {
            out.extend(folder_contents(user, item).await?.iter().map(|i| i.id));
        }
    }
    Ok(out)
}
