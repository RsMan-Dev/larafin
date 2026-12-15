//! The sync's rules without I/O: which movies make a collection, and which of them still need adding.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: u64,
    pub name: String,
}

/// The TMDB collections holding at least `min` of the movies (item id, collection), with their item ids.
pub fn group(movies: &[(String, Collection)], min: f64) -> Vec<(Collection, Vec<String>)> {
    let mut groups: BTreeMap<u64, (&Collection, Vec<String>)> = BTreeMap::new();
    for (item, collection) in movies {
        let (_, items) = groups.entry(collection.id).or_insert((collection, Vec::new()));
        if !items.contains(item) {
            items.push(item.clone());
        }
    }
    groups
        .into_values()
        .filter(|(_, items)| items.len() as f64 >= min)
        .map(|(collection, items)| (collection.clone(), items))
        .collect()
}

/// The members not added before: a movie added once is never added again, even if someone removed it.
pub fn missing(members: &[String], added: &[String]) -> Vec<String> {
    members.iter().filter(|m| !added.contains(*m)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie(item: &str, id: u64) -> (String, Collection) {
        (item.into(), Collection { id, name: format!("Saga {id}") })
    }

    #[test]
    fn movies_group_by_collection() {
        let movies = [movie("a", 1), movie("b", 2), movie("c", 1), movie("d", 2), movie("e", 2), movie("f", 3)];
        let found = group(&movies, 2.0);
        let groups: Vec<(u64, Vec<&str>)> = found
            .iter()
            .map(|(c, items)| (c.id, items.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(groups, vec![(1, vec!["a", "c"]), (2, vec!["b", "d", "e"])]);
    }

    #[test]
    fn min_movies_drops_small_collections() {
        let movies = [movie("a", 1), movie("b", 1), movie("c", 2)];
        assert!(group(&movies, 3.0).is_empty());
        assert_eq!(group(&movies, 1.0).len(), 2);
    }

    #[test]
    fn a_movie_counts_once() {
        let movies = [movie("a", 1), movie("a", 1)];
        assert!(group(&movies, 2.0).is_empty());
    }

    #[test]
    fn only_members_not_added_yet_are_missing() {
        let members = vec!["a".to_string(), "b".into(), "c".into()];
        assert_eq!(missing(&members, &["b".to_string()]), vec!["a", "c"]);
        assert!(missing(&members, &members).is_empty());
    }
}
