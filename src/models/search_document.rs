use std::collections::BTreeSet;

use laravel::search;
use laravel::str::Uuid;

use crate::models::{Item, Person};

/// Meilisearch matches whole words and prefixes, so each word's suffixes are indexed for a term inside a word.
pub(crate) fn suffixes(key: &str) -> String {
    let words: BTreeSet<&str> = key
        .split_whitespace()
        .flat_map(|word| word.char_indices().skip(1).map(move |(at, _)| &word[at..]))
        .filter(|suffix| suffix.chars().count() >= 3)
        .collect();
    words.into_iter().collect::<Vec<_>>().join(" ")
}

/// The code of the first character, 0 for an empty name: the search engine compares it with `initial`, a number.
pub(crate) fn initial_code(sort_name: &str) -> i64 {
    sort_name.chars().next().map_or(0, |c| i64::from(u32::from(c)))
}

/// The marks of `Item` move here: a model with a search document carries none.
#[derive(search::Document)]
pub(crate) struct ItemDocument {
    #[search(filterable)]
    library_id: Option<Uuid>,
    #[search(filterable)]
    parent_id: Option<Uuid>,
    #[search(filterable)]
    series_id: Option<Uuid>,
    #[search(filterable)]
    kind: String,
    #[search]
    search_name: String,
    #[search]
    sort_name: String,
    #[search]
    original_title: Option<String>,
    #[search(filterable)]
    year: Option<i32>,
    #[search(filterable)]
    lock_data: bool,
    #[search(filterable)]
    open_access: bool,
    #[search(filterable)]
    primary_version_id: Option<Uuid>,
    #[search(filterable)]
    owner_id: Option<Uuid>,
    #[search]
    suffixes: String,
    #[search(filterable)]
    initial: i64,
    #[search(filterable)]
    studios: Vec<String>,
    #[search(filterable)]
    clean_tags: Vec<String>,
    #[search(filterable)]
    artists: Vec<String>,
}

impl From<&Item> for ItemDocument {
    fn from(item: &Item) -> Self {
        Self {
            library_id: item.library_id,
            parent_id: item.parent_id,
            series_id: item.series_id,
            kind: item.kind.clone(),
            search_name: item.search_name.clone(),
            sort_name: item.sort_name.clone(),
            original_title: item.original_title.clone(),
            year: item.year,
            lock_data: item.lock_data,
            open_access: item.open_access,
            primary_version_id: item.primary_version_id,
            owner_id: item.owner_id,
            // The database engine matches the original title by substring too.
            suffixes: suffixes(&format!("{} {}", item.search_name, item.original_title.as_deref().map(Item::search_key).unwrap_or_default())),
            initial: initial_code(&item.sort_name),
            studios: item.studios.as_deref().cloned().unwrap_or_default(),
            clean_tags: item.clean_tags.as_deref().cloned().unwrap_or_default(),
            artists: item.artists.as_deref().cloned().unwrap_or_default(),
        }
    }
}

#[derive(search::Document)]
pub(crate) struct PersonDocument {
    #[search]
    name: String,
    #[search]
    suffixes: String,
}

impl From<&Person> for PersonDocument {
    fn from(person: &Person) -> Self {
        Self {
            name: person.name.clone(),
            suffixes: suffixes(&person.search_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{initial_code, suffixes};

    #[test]
    fn suffixes_index_the_word_ends() {
        let s = suffixes("neneh superstar");
        for part in ["uperstar", "perstar", "erstar", "rstar", "star", "tar", "eneh", "neh"] {
            assert!(s.split(' ').any(|w| w == part), "{part} missing from {s:?}");
        }
        for part in ["superstar", "neneh", "ar"] {
            assert!(!s.split(' ').any(|w| w == part), "{part} should not be in {s:?}");
        }
        assert_eq!(suffixes("the"), "");
        assert_eq!(suffixes(""), "");
        assert_eq!(suffixes("été"), "");
        assert_eq!(suffixes("aaaa aaa"), "aaa");
    }

    #[test]
    fn initial_is_the_first_character_code() {
        assert_eq!(initial_code("sarah"), 's' as i64);
        assert_eq!(initial_code("été"), 'é' as i64);
        assert_eq!(initial_code(""), 0);
    }
}
