//! How a playlist moves to its list's items: additions and removals, so the entries it has keep their place. Larafin appends
//! additions, so a playlist whose kept entries and additions would not read in the list's order is emptied and filled again.

use std::collections::HashSet;

/// The items to add, and the entries to remove, so that the playlist holds `wanted` once each, in that order. `current` is
/// each entry as (item id, entry id).
pub fn diff(current: &[(String, String)], wanted: &[String]) -> (Vec<String>, Vec<String>) {
    let want: HashSet<&str> = wanted.iter().map(String::as_str).collect();
    let have: HashSet<&str> = current.iter().map(|(item, _)| item.as_str()).collect();
    let mut kept = HashSet::new();
    let mut order = Vec::new();
    let mut removes = Vec::new();
    for (item, entry) in current {
        if want.contains(item.as_str()) && kept.insert(item.as_str()) {
            order.push(item.as_str());
        } else {
            removes.push(entry.clone());
        }
    }
    let adds: Vec<String> = wanted.iter().filter(|item| !have.contains(item.as_str())).cloned().collect();
    if order.iter().copied().chain(adds.iter().map(String::as_str)).eq(wanted.iter().map(String::as_str)) {
        (adds, removes)
    } else {
        (wanted.to_vec(), current.iter().map(|(_, entry)| entry.clone()).collect())
    }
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
    fn a_playlist_in_the_list_order_is_left_alone() {
        let current = entries(&[("a", "ea"), ("b", "eb")]);
        assert_eq!(diff(&current, &ids(&["a", "b"])), (vec![], vec![]));
    }

    #[test]
    fn a_playlist_out_of_order_is_emptied_and_filled() {
        let current = entries(&[("b", "eb"), ("a", "ea")]);
        assert_eq!(diff(&current, &ids(&["a", "b"])), (ids(&["a", "b"]), ids(&["eb", "ea"])));
    }

    #[test]
    fn an_addition_after_the_kept_entries_keeps_the_others_in_place() {
        let current = entries(&[("a", "ea"), ("x", "ex")]);
        assert_eq!(diff(&current, &ids(&["a", "b"])), (ids(&["b"]), ids(&["ex"])));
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
