use laravel::prelude::*;

use larafin_db::{AdminPolicy, Item, User};

pub(crate) async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_subtitles, ()).await?;
    Item::query().with(Item::media).filter(Item::id.eq(larafin_ids::parse_id(id).or_abort(404)?)).first().await?.or_abort(404)
}

/// A video the caller may manage subtitles for; any other item is not found, as Jellyfin's `GetItemById<Video>`.
pub(crate) async fn video(user: &User, id: &str) -> laravel::Result<Item> {
    let item = editable(user, id).await?;
    matches!(item.kind.as_str(), "Movie" | "Episode" | "Video" | "MusicVideo" | "Trailer").then_some(item).or_abort(404)
}
