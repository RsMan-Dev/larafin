use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Channel, Genre, Item, Person, User, UserItem};
use larafin_ids::parse_id;
use larafin_item_query::{all_studio_names, find_visible};

/// The item at `id` when the user can see it; none for a person, genre or studio, or an unknown id.
pub(crate) async fn visible_item(id: &str, user: &User) -> laravel::Result<Option<Item>> {
    find_visible(parse_id(id).or_abort(404)?, user).await
}

/// The item at `id`, or 404 when missing or outside the user's libraries.
pub(crate) async fn find_item(id: &str, user: &User) -> laravel::Result<Item> {
    visible_item(id, user).await?.or_abort(404)
}

/// The person, genre, Live TV channel or studio at `id` as its kind and name, or none. A studio's id is the hash of its name.
// shortcut: a music genre shares its row with the genre of that name and answers as `Genre-`; split them if a client reads the MusicGenre key.
pub(crate) async fn named(id: &str) -> laravel::Result<Option<(&'static str, String)>> {
    let Some(uuid) = parse_id(id) else { return Ok(None) };
    if let Some(person) = Person::find(uuid).await? {
        return Ok(Some(("Person", person.name)));
    }
    if let Some(genre) = Genre::find(uuid).await? {
        return Ok(Some(("Genre", genre.name)));
    }
    if let Some(channel) = Channel::find(uuid).await? {
        return Ok(Some(("TvChannel", channel.name)));
    }
    Ok(all_studio_names().await?.into_iter().find(|name| larafin_item_resources::studio_id(name) == id).map(|name| ("Studio", name)))
}

/// The user's row for the item, created when it is missing.
pub(crate) async fn user_item(user: &User, item_id: Uuid) -> laravel::Result<UserItem> {
    UserItem::first_or_create(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item_id), create!(UserItem { user_id: user.id, item_id, .. })).await
}
