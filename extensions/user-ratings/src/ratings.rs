//! One user's notes and one item's total, moved together: the average needs no pass over the users.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Most notes one user keeps.
pub const LIMIT: usize = 20000;

pub type Notes = BTreeMap<String, Note>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub stars: u8,
    pub at: u64,
}

/// The sum of the half-star notes of an item, and how many there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Total {
    pub sum: u64,
    pub count: u64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Mine {
    pub id: String,
    pub stars: u8,
    pub at: u64,
}

/// Half-stars: 1 is half a star, 10 is five stars.
pub fn valid(stars: u64) -> bool {
    (1..=10).contains(&stars)
}

pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Whether a user with `count` notes may take one more.
pub fn room(count: usize) -> bool {
    count < LIMIT
}

/// Adds the stars of a new note to the total, replacing the `old` note's when there is one.
pub fn set(total: &mut Total, old: Option<Note>, stars: u8) {
    if let Some(old) = old {
        unlink(total, old.stars);
    }
    total.sum += u64::from(stars);
    total.count += 1;
}

pub fn unlink(total: &mut Total, stars: u8) {
    total.sum = total.sum.saturating_sub(u64::from(stars));
    total.count = total.count.saturating_sub(1);
}

/// The average in stars with one decimal; None without notes.
pub fn average(total: &Total) -> Option<f64> {
    (total.count > 0).then(|| (total.sum as f64 * 5.0 / total.count as f64).round() / 10.0)
}

/// The notes of a user, the latest first.
pub fn mine(notes: &Notes) -> Vec<Mine> {
    let mut list: Vec<Mine> = notes.iter().map(|(id, n)| Mine { id: id.clone(), stars: n.stars, at: n.at }).collect();
    list.sort_by_key(|m| std::cmp::Reverse(m.at));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> String {
        format!("{n:032x}")
    }

    #[test]
    fn the_average_follows_adds_changes_and_removals() {
        let note = |stars| Note { stars, at: 0 };
        let mut total = Total::default();
        set(&mut total, None, 7);
        assert_eq!(average(&total), Some(3.5));
        set(&mut total, None, 8);
        assert_eq!(average(&total), Some(3.8));
        set(&mut total, Some(note(7)), 3);
        assert_eq!(total, Total { sum: 11, count: 2 });
        assert_eq!(average(&total), Some(2.8));
        unlink(&mut total, 3);
        assert_eq!(average(&total), Some(4.0));
        unlink(&mut total, 8);
        assert_eq!(total, Total::default());
        assert_eq!(average(&total), None);
    }

    #[test]
    fn stars_are_half_steps_from_one_to_ten() {
        assert!(!valid(0));
        assert!(valid(1));
        assert!(valid(10));
        assert!(!valid(11));
    }

    #[test]
    fn a_user_keeps_at_most_the_limit() {
        assert!(room(LIMIT - 1));
        assert!(!room(LIMIT));
    }

    #[test]
    fn mine_lists_the_latest_first() {
        let mut notes = Notes::new();
        for (n, at) in [(1, 10), (2, 30), (3, 20)] {
            notes.insert(id(n), Note { stars: 4, at });
        }
        let ids: Vec<String> = mine(&notes).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, [id(2), id(3), id(1)]);
    }
}
