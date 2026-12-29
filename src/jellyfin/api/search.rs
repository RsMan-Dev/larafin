//! Jellyfin 12.4's search: its SQL provider's scored candidates, behind `/Items?SearchTerm` and `/Search/Hints`.
use laravel::db::{self, Condition};
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::api::browse::{Named, PersonResource, PersonView, all_genres, all_studio_names, favorite_names, name_user_data};
use crate::jellyfin::api::items::{ItemQuery, by_score, conditions, engine_conditions};
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use crate::jellyfin::resources;
use crate::jellyfin::shape::Shape;
use crate::models::{Item, Person, PlaylistUser, User};

pub(crate) enum Hit {
    Item(Box<Item>),
    Person(Person),
    Genre(Uuid, String),
    Studio(String),
}

pub(crate) struct Candidate {
    pub(crate) score: u8,
    /// The engine's place for the hit, which ranks exact words above typos within a score; 0 for SQL's.
    pub(crate) rank: usize,
    id: String,
    /// Jellyfin's SortName: the item's, a person's own name, a genre's or studio's sort key.
    pub(crate) sort: String,
    pub(crate) hit: Hit,
}

/// Jellyfin's search score of a name for a term, both as search keys: exact 100, prefix 80, word prefix 75, else 50.
pub(crate) fn score(name: &str, key: &str) -> u8 {
    let name = Item::search_key(name);
    if name == key {
        100
    } else if name.starts_with(key) {
        80
    } else if name.contains(&format!("{key} ")) {
        75
    } else {
        50
    }
}

/// Whether the request lets in results of this kind (genres, people and studios are never under a parent).
fn wants(query: &ItemQuery, kind: &str) -> bool {
    let listed = |list: &Option<String>| list.as_deref().is_some_and(|l| larafin_media_source::csv(l).iter().any(|k| k.eq_ignore_ascii_case(kind)));
    query.parent_id.is_none() && query.media_types.as_deref().is_none_or(str::is_empty) && !listed(&query.exclude_item_types)
        && query.include_item_types.as_deref().is_none_or(|_| listed(&query.include_item_types))
}

/// The configured search engine's driver, such as `meilisearch`; `database` and `discard` answer with SQL.
pub(crate) fn engine_driver() -> String {
    laravel::config().section::<laravel::config::search::Search>().engine.driver().to_owned()
}

fn item_candidate(item: Item, key: &str, rank: usize) -> Candidate {
    Candidate { score: score(&item.name, key), rank, id: item.id.simple().to_string(), sort: item.sort_name.clone(), hit: Hit::Item(Box::new(item)) }
}

/// The engine's matches of `key` under `filters`, at most `limit`; the filters join by AND, as `filter` does.
async fn engine_search(key: &str, filters: Vec<Condition>, limit: u64) -> laravel::Result<Vec<Item>> {
    // Keys, then the bare rows: `get` would eager-load the relations `indexed` loads for the search document.
    let keys = filters.into_iter().fold(Item::search(key), |search, c| search.filter(c)).limit(limit).keys().await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Item::query().filter(Item::id.is_in(keys.clone())).get().await?;
    items.sort_by_key(|item| keys.iter().position(|k| *k == item.id));
    Ok(items)
}

/// The items the engine ranks and limits itself, and the playlists the user may read: open ones, and their own; a
/// restricted user's `visible` holds those playlists too, as in `engine_keys`.
async fn engine_items(user: &User, key: &str, engine: &[Condition], limit: u64) -> laravel::Result<Vec<Candidate>> {
    let filters = if super::access::restricted(user) {
        std::iter::once(super::access::visible_engine(user).await?).chain(engine.iter().cloned()).collect()
    } else {
        let own = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).pluck(PlaylistUser::playlist_id).await?;
        let open = Item::kind.ne("Playlist") | Item::open_access.eq(true);
        // An empty `id IN []` is left out rather than sent to the engine.
        let readable = if own.is_empty() { open } else { open | Item::id.is_in(own) };
        std::iter::once(readable).chain(engine.iter().cloned()).collect()
    };
    Ok(engine_search(key, filters, limit).await?.into_iter().enumerate().map(|(rank, i)| item_candidate(i, key, rank)).collect())
}

/// The provider's `limit` best matches of every kind: by score, ties by id, as `SqlSearchProvider` takes them.
pub(crate) async fn candidates(user: &User, query: &ItemQuery, term: &str, limit: u64) -> laravel::Result<Vec<Candidate>> {
    let rules = crate::models::current_sort_rules().await?;
    let key = Item::search_key(term);
    if key.is_empty() {
        return Ok(Vec::new());
    }
    let engine = if matches!(engine_driver().as_str(), "database" | "discard") { None } else { engine_conditions(user, query).await? };
    let mut found: Vec<Candidate> = match &engine {
        Some(conds) => engine_items(user, &key, conds, limit).await?,
        None => {
            let base = conditions(user, query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
            by_score(base, term).order_by(Item::id).limit(limit).get().await?.into_iter().map(|i| item_candidate(i, &key, 0)).collect()
        }
    };
    // shortcut: the provider ranks before the other filters apply, here they narrow the items first; people, genres
    // and studios match none of them so they leave. Rank on the bare search if a client combines both.
    let mut bare = query.clone();
    (bare.search_term, bare.include_item_types, bare.exclude_item_types, bare.media_types) = (None, None, None, None);
    let narrowed = bare.has_filters();
    if !narrowed && wants(query, "Person") {
        let people = if engine.is_some() {
            Person::search(key.clone()).limit(limit).get().await?
        } else {
            Person::query()
                .filter(Person::search_name.contains(&key) | Person::sort_name.contains(rules.key(term)))
                .order_by(db::expr(Person::search_name.eq(key.as_str())).desc())
                .order_by(db::expr(Person::search_name.starts_with(&key)).desc())
                .order_by(db::expr(Person::search_name.starts_with(&key) | Person::search_name.contains(format!("{key} "))).desc())
                .order_by(Person::id)
                .limit(limit)
                .get()
                .await?
        };
        let ranked = engine.is_some();
        found.extend(people.into_iter().enumerate().map(|(at, p)| Candidate { score: score(&p.name, &key), rank: if ranked { at } else { 0 }, id: p.id.simple().to_string(), sort: p.name.clone(), hit: Hit::Person(p) }));
    }
    if !narrowed && wants(query, "Genre") {
        found.extend(all_genres().await?.into_iter().filter(|(_, name)| Item::search_key(name).contains(&key))
            .map(|(id, name)| Candidate { score: score(&name, &key), rank: 0, id: id.simple().to_string(), sort: rules.key(&name), hit: Hit::Genre(id, name) }));
    }
    if !narrowed && wants(query, "Studio") {
        found.extend(all_studio_names().await?.into_iter().filter(|name| Item::search_key(name).contains(&key))
            .map(|name| Candidate { score: score(&name, &key), rank: 0, id: resources::studio_id(&name), sort: rules.key(&name), hit: Hit::Studio(name) }));
    }
    found.sort_by(|a, b| b.score.cmp(&a.score).then(a.rank.cmp(&b.rank)).then_with(|| a.id.cmp(&b.id)));
    found.truncate(limit as usize);
    Ok(found)
}

/// The primary strength of ICU's root collation, which LINQ's culture comparer uses, for Latin text: case and
/// accents ignored, punctuation before digits before letters, in ICU's punctuation order.
fn collation_key(text: &str) -> String {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    Item::remove_diacritics(text).to_lowercase().chars()
        .map(|c| PUNCTUATION.find(c).map_or(c, |i| char::from(1 + i as u8)))
        .collect()
}

/// One result of `/Items?SearchTerm`: an item, or a person, genre or studio as Jellyfin's item query returns them.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Found {
    Item(Box<ItemResource>),
    Person(PersonResource),
    Genre(Named),
    Studio(Named),
}

/// `/Items?SearchTerm` as 12.4 answers it: three times `Limit` candidates (100 without one), by score then sort name,
/// counted and paged after.
pub(crate) async fn items(user: &User, query: &ItemQuery, term: &str, shape: Shape, server_id: &str) -> laravel::Result<(ItemView, PersonView, Page<Found>)> {
    let mut found = candidates(user, query, term, query.limit.map_or(100, |l| l * 3)).await?;
    found.sort_by_cached_key(|c| (std::cmp::Reverse(c.score), c.rank, collation_key(&c.sort)));
    let total_record_count = found.len() as u64;
    let start_index = query.start_index;
    let window: Vec<Candidate> = found.into_iter().skip(start_index as usize).take(query.limit.map_or(usize::MAX, |l| l as usize)).collect();
    // Items are rendered together; `order` keeps each hit's slot, `None` for the next item.
    let (mut kept, mut order) = (Vec::new(), Vec::new());
    for c in window {
        match c.hit {
            Hit::Item(item) => {
                kept.push(*item);
                order.push(None);
            }
            other => order.push(Some(other)),
        }
    }
    let only_items = kept.len() == order.len();
    let user_data = shape.user_data();
    let view = listing::view(&mut kept, user, server_id, shape).await?;
    let mut rendered = kept.into_iter();
    let favorites = if only_items || !user_data { Default::default() } else { favorite_names(user).await? };
    let data = |kind: &str, name: &str, id: &str| user_data.then(|| name_user_data(kind, name, id, favorites.contains(id)));
    let items = order.into_iter().filter_map(|hit| match hit {
        None | Some(Hit::Item(_)) => rendered.next().map(|r| Found::Item(Box::new(ItemResource(r)))),
        Some(Hit::Person(p)) => Some(Found::Person(PersonResource(p))),
        Some(Hit::Genre(id, name)) => {
            let key = id.simple().to_string();
            Some(Found::Genre(Named::new("Genre", key.clone(), &name, server_id, data("Genre", &name, &key))))
        }
        Some(Hit::Studio(name)) => {
            let id = resources::studio_id(&name);
            Some(Found::Studio(Named::new("Studio", id.clone(), &name, server_id, data("Studio", &name, &id))))
        }
    }).collect();
    let persons = PersonView { server_id: server_id.to_owned(), favorites, user_data, tally: None };
    Ok((view, persons, Page { items, total_record_count, start_index, owner_id: None }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn collation_key_orders_as_icu() {
        let mut names = ["Spider-Man 2", "Spider-Man (2002)", "spider-man : No Way Home", "Víctor", "Victor", "Vic"];
        names.sort_by_key(|n| super::collation_key(n));
        assert_eq!(names, ["spider-man : No Way Home", "Spider-Man (2002)", "Spider-Man 2", "Vic", "Víctor", "Victor"]);
    }
}
