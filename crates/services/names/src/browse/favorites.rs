//! The favorites among the names: the persons, genres and studios the user marked.

use std::collections::HashSet;

use larafin_db::{NameFavorite, User};

/// The `name_id`s of the persons, genres and studios the user marked as favorite.
pub async fn favorite_names(user: &User) -> laravel::Result<HashSet<String>> {
    Ok(NameFavorite::query().filter(NameFavorite::user_id.eq(user.id)).pluck(NameFavorite::name_id).await?.into_iter().collect())
}
