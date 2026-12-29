//! The import itself: reads Jellyfin's tables, empties ours and fills them in one transaction, then rebuilds what is derived from them.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use laravel::db::{self, Values};
use laravel::str::Uuid;

use crate::convert::media_rel;
use crate::data::ItemData;
use crate::extras::extras;
use crate::items::{BASE_COLUMNS, Base, Item, item};
use crate::kinds::KINDS;
use crate::tables::write;
use larafin_db::{Media, SeriesProgress};

const TABLES: [&str; 16] = ["name_favorites", "channel_ratings", "collection_item", "playlist_entries", "playlist_users", "display_preferences", "user_item", "devices", "users", "item_person", "genre_item", "item_values", "people", "genres", "items", "libraries"];

#[derive(Debug)]
pub struct Counts {
    pub libraries: u64,
    pub items: u64,
    pub genres: u64,
    pub people: u64,
    pub users: u64,
    pub devices: u64,
    pub user_items: u64,
    pub playlists: u64,
    pub api_keys: u64,
    pub settings: u64,
}

/// Empties our tables, then fills them from Jellyfin's database, its data folder `config_dir` and its `settings_dir`.
pub async fn run(config_dir: &Path, settings_dir: &Path) -> laravel::Result<Counts> {
    let base: Vec<Base> = db::table("BaseItems").connection("jellyfin").select(BASE_COLUMNS).get().await?;
    let libraries = crate::libraries::libraries(config_dir, &base).await?;
    let persons: HashMap<String, Uuid> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Entities.Person"))
        .filter_map(|b| Some((b.Name.clone()?, b.Id)))
        .collect();
    let extra = extras().await?;
    let by_path: HashMap<String, Uuid> = base.iter().filter_map(|b| Some((media_rel(b.Path.as_deref()?)?.to_owned(), b.Id))).collect();
    let linked = crate::lists::linked(&by_path).await?;
    let named = crate::people::name_kinds(&base);
    let parents: HashSet<Uuid> = base.iter().filter(|b| KINDS.iter().any(|(suffix, _)| b.r#Type.ends_with(suffix))).map(|b| b.Id).collect();
    let playlist_data: HashMap<Uuid, ItemData> = base
        .iter()
        .filter(|b| b.r#Type.ends_with("Playlists.Playlist"))
        .map(|b| (b.Id, ItemData::parse(b.Data.as_deref())))
        .collect();
    let items: Vec<Item> = base.into_iter().filter_map(|b| item(b, &libraries, &extra, &parents)).collect();

    let ids: HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let of_kind = |kind: &str| -> HashSet<Uuid> { items.iter().filter(|i| i.kind == kind).map(|i| i.id).collect() };
    let collection_rows = crate::lists::collection_rows(&linked, &of_kind("BoxSet"), &ids);
    let playlists = of_kind("Playlist");
    let entry_rows = crate::lists::entry_rows(&linked, &playlists, &ids);
    let library_rows: Vec<Values> = libraries.iter().map(crate::libraries::library).collect();
    let mut media_rows: Vec<(Uuid, Media)> = Vec::new();
    let mut value_rows: Vec<Values> = Vec::new();
    let item_rows: Vec<Values> = items.into_iter().map(|i| {
        media_rows.extend(i.media.map(|m| (i.id, m)));
        value_rows.extend(i.value_rows);
        i.values
    }).collect();
    let (genre_rows, genre_item_rows, genre_ids) = crate::people::genres(&ids).await?;
    let (person_rows, item_person_rows) = crate::people::people(&ids, &persons, &extra).await?;
    let (user_rows, device_rows, user_ids) = crate::accounts::accounts().await?;
    let user_item_rows = crate::user_data::user_items(&ids, &user_ids).await?;
    let name_favorite_rows = crate::user_data::name_favorites(&named, &persons, &genre_ids, &user_ids).await?;
    let channel_rating_rows = crate::user_data::channel_ratings(&user_ids).await?;
    let playlist_user_rows = crate::lists::user_rows(&playlist_data, &user_ids);
    let preference_rows = crate::display_preferences::display_preferences(&user_ids).await?;
    let sections = crate::sections::sections(settings_dir).await?;
    crate::people::named_images(config_dir, genre_ids.keys().cloned().collect()).await?;

    let mut counts = Counts {
        libraries: library_rows.len() as u64,
        items: item_rows.len() as u64,
        genres: genre_rows.len() as u64,
        people: person_rows.len() as u64,
        users: user_rows.len() as u64,
        devices: device_rows.len() as u64,
        user_items: user_item_rows.len() as u64,
        playlists: playlists.len() as u64,
        api_keys: 0,
        settings: sections.len() as u64,
    };

    counts.api_keys = db::transaction(async move |_| {
        for table in TABLES {
            db::table(table).delete().await?;
        }
        write("libraries", library_rows).await?;
        write("items", item_rows).await?;
        write("item_values", value_rows).await?;
        for (id, media) in media_rows {
            let mut item = larafin_db::Item::find_or_fail(id).await?;
            item.save_media(media).await?;
        }
        write("collection_item", collection_rows).await?;
        write("playlist_entries", entry_rows).await?;
        write("genres", genre_rows).await?;
        write("genre_item", genre_item_rows).await?;
        write("people", person_rows).await?;
        write("item_person", item_person_rows).await?;
        write("users", user_rows).await?;
        write("playlist_users", playlist_user_rows).await?;
        write("display_preferences", preference_rows).await?;
        write("name_favorites", name_favorite_rows).await?;
        write("devices", device_rows).await?;
        write("user_item", user_item_rows).await?;
        write("channel_ratings", channel_rating_rows).await?;
        crate::accounts::api_keys().await
    })
    .await?;
    // The raw writes above fire no model event, so the index takes the imported items, sets and people here.
    larafin_db::Item::rebuild_inherited().await?;
    larafin_db::Item::rebuild_languages().await?;
    laravel::search::sync(larafin_db::Item::query()).await?;
    larafin_accounts::forget().await?;
    let disk = laravel::storage::disk("local")?;
    for (key, value) in sections {
        disk.put(&larafin_preferences::file(&key)?, serde_json::to_vec(&value)?).await?;
    }
    larafin_db::episode_order::rebuild(larafin_db::Item::kind.eq("Episode")).await?;
    SeriesProgress::rebuild().await?;
    larafin_scan::refresh_statistics().await?;
    Ok(counts)
}
