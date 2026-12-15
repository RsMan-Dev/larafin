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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_holds_at_most_its_limit() {
        assert!(room(LIMIT - 1));
        assert!(!room(LIMIT));
    }
}
