use laravel::db::Condition;
use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_ids::parse_id;
use larafin_item_query::extras::visible;
use larafin_item_resources::{ItemResource, ItemView, Shape};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /items/{id}/special_features`: the owner's extras shown as special features, by sort name.
pub async fn special_features(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    let user = choice.user(me).await?;
    owned(&user, &id, Item::extra_type.is_in(larafin_item_resources::DISPLAYED), server_id()).await
}

/// `GET /users/{user_id}/items/{id}/special_features`
pub async fn special_features_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    special_features(user, Query(UserChoice::default()), Params(id)).await
}

/// `GET /items/{id}/local_trailers`: the owner's trailer files, by sort name.
pub async fn local_trailers(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    let user = choice.user(me).await?;
    owned(&user, &id, Item::extra_type.eq("Trailer"), server_id()).await
}

/// `GET /users/{user_id}/items/{id}/local_trailers`
pub async fn local_trailers_for_user(user: Authenticated<User>, Params((_, id)): Params<(String, String)>) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    local_trailers(user, Query(UserChoice::default()), Params(id)).await
}

/// The extras of a visible item matching `kind`, with every field as Jellyfin's default options.
pub(crate) async fn owned(user: &User, id: &str, kind: Condition, server_id: &str) -> laravel::Result<Scoped<ItemView, Vec<ItemResource>>> {
    let uid = parse_id(id).or_abort(404)?;
    let extras = async {
        let access = larafin_item_query::api_access::visible(user).await?;
        larafin_item_resources::eager(Item::query().filter(Item::owner_id.eq(uid) & kind & access).order_by(Item::sort_name), &Shape::full(), user).get().await
    };
    // Both run at once; visible's 404 wins over an error of the extras query.
    let (owner, extras) = tokio::join!(visible(user, id), extras);
    owner?;
    let mut extras = extras?;
    let view = larafin_item_resources::view(&mut extras, user, server_id, Shape::full()).await?;
    Ok(Scoped(view, extras.into_iter().map(ItemResource).collect()))
}
