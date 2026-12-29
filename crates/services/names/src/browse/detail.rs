//! The detail of a name known only by its name: Jellyfin's full JSON around the resource, with placeholders.

use std::collections::HashMap;

use laravel::db;
use laravel::prelude::*;
use serde::Serialize;

use larafin_item_resources::extends;

/// Jellyfin's full JSON of a genre, studio, year or artist known only by name: placeholders around the resource.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(bound = "T: schemars::JsonSchema")]
pub struct NameDetail<T> {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<T>")]
    resource: T,
    etag: String,
    date_created: String,
    can_delete: bool,
    can_download: bool,
    sort_name: String,
    chapters: Vec<String>,
    external_urls: Vec<String>,
    enable_media_source_display: bool,
    provider_ids: HashMap<String, String>,
    parent_id: Option<String>,
    people: Vec<String>,
    studios: Vec<String>,
    genre_items: Vec<String>,
    genres: Vec<String>,
    remote_trailers: Vec<String>,
    taglines: Vec<String>,
    tags: Vec<String>,
    locked_fields: Vec<String>,
    local_trailer_count: u32,
    special_feature_count: u32,
    play_access: &'static str,
    lock_data: bool,
}

/// `resource` as Jellyfin's `CreateItemByName` item named `name`, which exists for any name once asked for.
pub async fn name_detail<T>(resource: T, name: &str) -> laravel::Result<NameDetail<T>> {
    let rules = larafin_db::current_sort_rules().await?;
    // Jellyfin dates a name by its metadata folder, made during the first scan: the oldest item here.
    // The oldest item costs a scan of the items: cached a minute.
    // shortcut: a name dated by a scan that adds an older item shows the old date up to a minute late.
    let first: Option<laravel::time::Timestamp> =
        laravel::cache::store("memory")?.remember("jellyfin.first_created", 1.minutes(), || async { db::table("items").min("created_at").await }).await?;
    let date_created = first.map_or_else(|| larafin_ids::NEVER.to_owned(), |d| d.to_string());
    Ok(NameDetail { resource, etag: larafin_db::name_id::etag(&format!("{name}{date_created}")), date_created, can_delete: false, can_download: false,
        sort_name: rules.key(name), chapters: Vec::new(), external_urls: Vec::new(), enable_media_source_display: true, provider_ids: HashMap::new(), parent_id: None,
        people: Vec::new(), studios: Vec::new(), genre_items: Vec::new(), genres: Vec::new(), remote_trailers: Vec::new(), taglines: Vec::new(), tags: Vec::new(),
        locked_fields: Vec::new(), local_trailer_count: 0, special_feature_count: 0, play_access: "Full", lock_data: false })
}
