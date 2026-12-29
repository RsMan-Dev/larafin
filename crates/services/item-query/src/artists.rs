//! The artists a query names: by the names on their tracks and albums, as Jellyfin matches them.
use laravel::db::Condition;
use laravel::str::Uuid;

use crate::conditions::any_of;
use larafin_db::Item;
use larafin_ids::csv_ids;

/// The names of the music artists with these ids.
pub(crate) async fn artist_names(ids: &str) -> laravel::Result<Vec<String>> {
    let ids: Vec<Uuid> = csv_ids(ids);
    Item::query().filter(Item::kind.eq("MusicArtist") & Item::id.is_in(ids)).pluck(Item::name).await
}

/// Items whose artists include one of these names; none when the list is empty.
pub(crate) fn with_artist(names: &[String]) -> Condition {
    any_of(names.iter().map(|n| Item::artists.json_contains(n.as_str())))
}

/// The albums of these artists, and their tracks; an album not migrated yet has its `artists` as album artists.
pub(crate) fn with_album_artist(names: &[String]) -> Condition {
    let own = names.iter().map(|n| Item::album_artist_list.json_contains(n.as_str()) | (Item::album_artist_list.is_null() & Item::artists.json_contains(n.as_str()))).reduce(|a, b| a | b);
    let own = own.unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()));
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & own).select_column(Item::id);
    Item::id.is_in(albums.clone()) | Item::parent_id.is_in(albums)
}
