//! Jellyfin 12.4's search: its SQL provider's scored candidates, behind `/Items?SearchTerm` and `/Search/Hints`.
use laravel::db;
use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::api::browse::{GenreResource, Paged, PersonResource, StudioResource, all_genres, all_studio_names, favorite_names, genre_resource, name_user_data, person_resource, studio_resource};
use crate::jellyfin::api::items::{ItemQuery, by_score, conditions};
use crate::jellyfin::api::listing;
use crate::jellyfin::resources::{self, ItemResource};
use crate::jellyfin::shape::Shape;
use crate::models::{Item, Person, User};

pub(crate) enum Hit {
    Item(Item),
    Person(Person),
    Genre(Uuid, String),
    Studio(String),
}

pub(crate) struct Candidate {
    pub(crate) score: u8,
    id: String,
    /// Jellyfin's SortName: the item's, a person's own name, a genre's or studio's sort key.
    pub(crate) sort: String,
    pub(crate) hit: Hit,
}

/// Jellyfin's search score of a name for a term, both as search keys: exact 100, prefix 80, word prefix 75, else 50.
fn score(name: &str, key: &str) -> u8 {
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
    let listed = |list: &Option<String>| list.as_deref().is_some_and(|l| l.split(',').any(|k| k.trim().eq_ignore_ascii_case(kind)));
    query.parent_id.is_none() && query.media_types.as_deref().is_none_or(str::is_empty) && !listed(&query.exclude_item_types)
        && query.include_item_types.as_deref().is_none_or(|_| listed(&query.include_item_types))
}

/// The provider's `limit` best matches of every kind: by score, ties by id, as `SqlSearchProvider` takes them.
pub(crate) async fn candidates(user: &User, query: &ItemQuery, term: &str, limit: u64) -> laravel::Result<Vec<Candidate>> {
    let key = Item::search_key(term);
    if key.is_empty() {
        return Ok(Vec::new());
    }
    let base = conditions(user, query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let items = by_score(base, term).order_by(Item::id).limit(limit).get().await?;
    let mut found: Vec<Candidate> = items.into_iter().map(|i| Candidate { score: score(&i.name, &key), id: i.id.simple().to_string(), sort: i.sort_name.clone(), hit: Hit::Item(i) }).collect();
    // shortcut: the provider ranks before the other filters apply, here they narrow the items first; people, genres
    // and studios match none of them so they leave. Rank on the bare search if a client combines both.
    let mut bare = query.clone();
    (bare.search_term, bare.include_item_types, bare.exclude_item_types, bare.media_types) = (None, None, None, None);
    let narrowed = bare.has_filters();
    if !narrowed && wants(query, "Person") {
        let people = Person::query()
            .filter(Person::search_name.contains(&key) | Person::sort_name.contains(Item::sort_key(term)))
            .order_by(db::expr(Person::search_name.eq(key.as_str())).desc())
            .order_by(db::expr(Person::search_name.starts_with(&key)).desc())
            .order_by(db::expr(Person::search_name.starts_with(&key) | Person::search_name.contains(format!("{key} "))).desc())
            .order_by(Person::id)
            .limit(limit)
            .get()
            .await?;
        found.extend(people.into_iter().map(|p| Candidate { score: score(&p.name, &key), id: p.id.simple().to_string(), sort: p.name.clone(), hit: Hit::Person(p) }));
    }
    if !narrowed && wants(query, "Genre") {
        found.extend(all_genres().await?.into_iter().filter(|(_, name)| Item::search_key(name).contains(&key))
            .map(|(id, name)| Candidate { score: score(&name, &key), id: id.simple().to_string(), sort: Item::sort_key(&name), hit: Hit::Genre(id, name) }));
    }
    if !narrowed && wants(query, "Studio") {
        found.extend(all_studio_names().await?.into_iter().filter(|name| Item::search_key(name).contains(&key))
            .map(|name| Candidate { score: score(&name, &key), id: resources::studio_id(&name), sort: Item::sort_key(&name), hit: Hit::Studio(name) }));
    }
    found.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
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

#[cfg(test)]
mod tests {
    #[test]
    fn collation_key_orders_as_icu() {
        let mut names = ["Spider-Man 2", "Spider-Man (2002)", "spider-man : No Way Home", "Víctor", "Victor", "Vic"];
        names.sort_by_key(|n| super::collation_key(n));
        assert_eq!(names, ["spider-man : No Way Home", "Spider-Man (2002)", "Spider-Man 2", "Vic", "Víctor", "Victor"]);
    }
}

/// One result of `/Items?SearchTerm`: an item, or a person, genre or studio as Jellyfin's item query returns them.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Found {
    Item(Box<ItemResource>),
    Person(PersonResource),
    Genre(GenreResource),
    Studio(StudioResource),
}

/// `/Items?SearchTerm` as 12.4 answers it: three times `Limit` candidates (100 without one), by score then sort name,
/// counted and paged after.
pub(crate) async fn items(user: &User, query: &ItemQuery, term: &str, shape: &Shape, server_id: &str) -> laravel::Result<Paged<Found>> {
    let mut found = candidates(user, query, term, query.limit.map_or(100, |l| l * 3)).await?;
    found.sort_by_cached_key(|c| (std::cmp::Reverse(c.score), collation_key(&c.sort)));
    let total_record_count = found.len() as u64;
    let start_index = query.start_index.unwrap_or(0);
    let window: Vec<Candidate> = found.into_iter().skip(start_index as usize).take(query.limit.map_or(usize::MAX, |l| l as usize)).collect();
    // Items are rendered together; `order` keeps each hit's slot, `None` for the next item.
    let (mut kept, mut order) = (Vec::new(), Vec::new());
    for c in window {
        match c.hit {
            Hit::Item(item) => {
                kept.push(item);
                order.push(None);
            }
            other => order.push(Some(other)),
        }
    }
    let mut rendered = listing::resources(&mut kept, user, server_id, shape).await?.into_iter();
    let favorites = if kept.len() == order.len() || !shape.user_data() { Default::default() } else { favorite_names(user).await? };
    let data = |kind: &str, name: &str, id: &str| shape.user_data().then(|| name_user_data(kind, name, id, favorites.contains(id)));
    let items = order.into_iter().filter_map(|hit| match hit {
        None | Some(Hit::Item(_)) => rendered.next().map(|r| Found::Item(Box::new(r))),
        Some(Hit::Person(p)) => {
            let id = p.id.simple().to_string();
            let mut resource = person_resource(&p, server_id);
            resource.user_data = data("Person", &p.name, &id);
            Some(Found::Person(resource))
        }
        Some(Hit::Genre(id, name)) => {
            let mut resource = genre_resource(id, &name, server_id);
            resource.user_data = data("Genre", &name, &id.simple().to_string());
            Some(Found::Genre(resource))
        }
        Some(Hit::Studio(name)) => {
            let mut resource = studio_resource(&name, server_id);
            resource.user_data = data("Studio", &name, &resource.id.clone());
            Some(Found::Studio(resource))
        }
    }).collect();
    Ok(Paged { items, total_record_count, start_index })
}
