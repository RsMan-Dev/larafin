//! Jellyfin 12.4's search: its SQL provider's scored candidates, behind `/Items?SearchTerm` and `/Search/Hints`.
use laravel::db::{self, Condition};

use crate::query::ItemQuery;
use larafin_db::Item;

/// The configured search engine's driver, such as `meilisearch`; `database` and `discard` answer with SQL.
pub fn engine_driver() -> String {
    laravel::config().section::<laravel::config::search::Search>().engine.driver().to_owned()
}

/// The engine's matches of `key` under `filters`, at most `limit`; the filters join by AND, as `filter` does.
pub async fn engine_search(key: &str, filters: Vec<Condition>, limit: u64) -> laravel::Result<Vec<Item>> {
    // Keys, then the bare rows: `get` would eager-load the relations `indexed` loads for the search document.
    let keys = filters.into_iter().fold(Item::search(key), |search, c| search.filter(c)).limit(limit).keys().await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Item::query().filter(Item::id.is_in(keys.clone())).get().await?;
    items.sort_by_key(|item| keys.iter().position(|k| *k == item.id));
    Ok(items)
}

/// The search term, unless blank.
pub fn searched(query: &ItemQuery) -> Option<&str> {
    query.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Exact names first, then prefixes, then word prefixes, then the rest: the tiers of Jellyfin's search score.
pub fn by_score(items: db::Builder<Item>, term: &str) -> db::Builder<Item> {
    let key = Item::search_key(term);
    items
        .order_by(db::expr(Item::search_name.eq(key.as_str())).desc())
        .order_by(db::expr(Item::search_name.starts_with(&key)).desc())
        // A prefix outranks a word prefix whether or not it is one too.
        .order_by(db::expr(Item::search_name.starts_with(&key) | Item::search_name.contains(format!("{key} "))).desc())
}
