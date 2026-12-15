//! How a playlist moves to its list's items: additions and removals only, so the entries it has keep their place.

use std::collections::HashSet;

/// The items to add, and the entries to remove, so that the playlist holds `wanted` once each. `current` is each entry as
/// (item id, entry id).
pub fn diff(current: &[(String, String)], wanted: &[String]) -> (Vec<String>, Vec<String>) {
    let want: HashSet<&str> = wanted.iter().map(String::as_str).collect();
    let have: HashSet<&str> = current.iter().map(|(item, _)| item.as_str()).collect();
    let mut kept = HashSet::new();
    let removes = current.iter().filter(|(item, _)| !want.contains(item.as_str()) || !kept.insert(item.as_str())).map(|(_, entry)| entry.clone()).collect();
    let adds = wanted.iter().filter(|item| !have.contains(item.as_str())).cloned().collect();
    (adds, removes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(i, e)| (i.to_string(), e.to_string())).collect()
    }

    fn ids(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn missing_items_are_added_and_unwanted_entries_removed() {
        let current = entries(&[("a", "ea"), ("b", "eb"), ("c", "ec")]);
        assert_eq!(diff(&current, &ids(&["b", "c", "d"])), (ids(&["d"]), ids(&["ea"])));
    }

    #[test]
    fn a_playlist_that_holds_the_list_is_left_alone() {
        let current = entries(&[("b", "eb"), ("a", "ea")]);
        assert_eq!(diff(&current, &ids(&["a", "b"])), (vec![], vec![]));
    }

    #[test]
    fn a_duplicate_entry_is_removed_once_and_the_first_kept() {
        let current = entries(&[("a", "e1"), ("a", "e2")]);
        assert_eq!(diff(&current, &ids(&["a"])), (vec![], ids(&["e2"])));
    }

    #[test]
    fn an_empty_playlist_gets_everything() {
        assert_eq!(diff(&[], &ids(&["x", "y"])), (ids(&["x", "y"]), vec![]));
    }
}
