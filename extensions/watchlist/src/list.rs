//! The watchlist itself: ids in the order they were added, with when, at most `LIMIT` of them.

use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub added: u64,
}

/// Adds `id` unless it is there already (`Ok(true)` when it was added); refused when the list is full.
pub fn add(list: &mut Vec<Entry>, id: &str, added: u64) -> Result<bool, &'static str> {
    if list.iter().any(|e| e.id == id) {
        return Ok(false);
    }
    if list.len() >= LIMIT {
        return Err("the list is full");
    }
    list.push(Entry { id: id.into(), added });
    Ok(true)
}

/// Removes `id`; true when it was there.
pub fn remove(list: &mut Vec<Entry>, id: &str) -> bool {
    let before = list.len();
    list.retain(|e| e.id != id);
    list.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> String {
        format!("{n:032x}")
    }

    #[test]
    fn an_id_is_added_once() {
        let mut list = Vec::new();
        assert_eq!(add(&mut list, &id(1), 10), Ok(true));
        assert_eq!(add(&mut list, &id(1), 20), Ok(false));
        assert_eq!(list, [Entry { id: id(1), added: 10 }]);
    }

    #[test]
    fn the_list_holds_at_most_its_limit() {
        let mut list = Vec::new();
        for n in 0..LIMIT {
            assert_eq!(add(&mut list, &id(n), 0), Ok(true));
        }
        assert_eq!(add(&mut list, &id(LIMIT), 0), Err("the list is full"));
        assert_eq!(add(&mut list, &id(0), 0), Ok(false));
        assert_eq!(list.len(), LIMIT);
    }

    #[test]
    fn an_id_is_removed() {
        let mut list = vec![Entry { id: id(1), added: 1 }, Entry { id: id(2), added: 2 }];
        assert!(remove(&mut list, &id(1)));
        assert!(!remove(&mut list, &id(1)));
        assert_eq!(list, [Entry { id: id(2), added: 2 }]);
    }
}
