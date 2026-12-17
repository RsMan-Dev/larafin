//! The watchlist's entries, one key per title: the id with when it was added, at most `LIMIT` of them.

use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub added: u64,
}

/// Whether a list of `count` titles may take one more.
pub fn room(count: usize) -> bool {
    count < LIMIT
}

/// The id of a new list: the time it is made, in base 36.
pub fn new_id(millis: u128) -> String {
    let (mut n, mut digits) = (millis, Vec::new());
    loop {
        digits.push(char::from_digit((n % 36) as u32, 36).unwrap());
        n /= 36;
        if n == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_holds_at_most_its_limit() {
        assert!(room(LIMIT - 1));
        assert!(!room(LIMIT));
    }

    #[test]
    fn a_list_id_is_its_time_in_base_36() {
        assert_eq!(new_id(0), "0");
        assert_eq!(new_id(35), "z");
        assert_eq!(new_id(36), "10");
    }
}
