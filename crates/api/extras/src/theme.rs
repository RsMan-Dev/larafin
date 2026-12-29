use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::User;
use larafin_item_query::{ThemeQuery, theme_page};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /items/{id}/theme_songs`
pub async fn theme_songs(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<ThemeQuery>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    theme_response(&user, &id, "ThemeSong", &query, server_id()).await
}

/// `GET /items/{id}/theme_videos`
pub async fn theme_videos(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<ThemeQuery>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    theme_response(&user, &id, "ThemeVideo", &query, server_id()).await
}

/// `theme_page` answered with its items loaded and shown in full.
pub(crate) async fn theme_response(user: &User, id: &str, extra_type: &str, query: &ThemeQuery, server_id: &str) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let mut page = theme_page(user, id, extra_type, query, server_id).await?;
    let view = larafin_item_resources::view(&mut page.items, user, server_id, Shape::full()).await?;
    Ok(Scoped(view, page.map(ItemResource)))
}
