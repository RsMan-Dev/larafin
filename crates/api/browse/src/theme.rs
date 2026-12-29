use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::User;
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ThemeMedia {
    theme_videos_result: Page<ItemResource>,
    theme_songs_result: Page<ItemResource>,
    soundtrack_songs_result: Page<ItemResource>,
}

/// `GET /items/{id}/theme_media`: the theme videos and songs; soundtracks are not kept, as in Jellyfin.
pub async fn theme_media(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<larafin_item_query::ThemeQuery>) -> laravel::Result<Scoped<ItemView, ThemeMedia>> {
    let mut theme_videos_result = larafin_item_query::theme_page(&user, &id, "ThemeVideo", &query, server_id()).await?;
    let mut theme_songs_result = larafin_item_query::theme_page(&user, &id, "ThemeSong", &query, server_id()).await?;
    let soundtrack_songs_result = Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: Some(Uuid::nil().simple().to_string()) };
    // One view for both lists: their items load together, then go back to their list.
    let videos = theme_videos_result.items.len();
    let mut all = std::mem::take(&mut theme_videos_result.items);
    all.append(&mut theme_songs_result.items);
    let view = larafin_item_resources::view(&mut all, &user, server_id(), Shape::full()).await?;
    theme_songs_result.items = all.split_off(videos);
    theme_videos_result.items = all;
    Ok(Scoped(view, ThemeMedia { theme_videos_result: theme_videos_result.map(ItemResource), theme_songs_result: theme_songs_result.map(ItemResource), soundtrack_songs_result: soundtrack_songs_result.map(ItemResource) }))
}
