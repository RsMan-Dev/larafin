use std::collections::HashSet;

use laravel::str::Uuid;

use larafin_ids::parse_id;
use larafin_item_query::ItemQuery;
use larafin_item_resources::Shape;

/// The favorite ids as the `id` columns of the names hold them.
pub(crate) fn favorite_uuids(favorites: &HashSet<String>) -> Vec<Uuid> {
    favorites.iter().filter_map(|id| parse_id(id)).collect()
}

/// Genres and studios are counted when the request lists item types or asks for `ItemCounts`.
pub(crate) fn counts_asked(query: &ItemQuery, shape: &Shape) -> bool {
    query.include_item_types.as_deref().is_some_and(|t| !t.is_empty()) || shape.has("ItemCounts")
}
