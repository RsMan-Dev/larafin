use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::User;
use larafin_ids::parse_id;
use larafin_item_query::find_visible;
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// IntroProviders: the videos the `intros` extensions play before an item, those the user may see, in their order.
pub async fn intros(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    find_visible(id, &user).await?.or_abort(404)?;
    let ids = larafin_extensions::intros(id, user.id).await;
    let mut found = Vec::new();
    for intro in ids {
        if let Some(item) = find_visible(intro, &user).await? {
            found.push(item);
        }
    }
    let total_record_count = found.len() as u64;
    let view = larafin_item_resources::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

pub async fn intros_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>, shape: Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    intros(user, Query(UserChoice::default()), Params(id), shape).await
}
