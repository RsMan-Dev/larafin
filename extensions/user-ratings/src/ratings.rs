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

/// Sets the note of `id`, and the total with it; refused when a new note would pass the limit.
pub fn set(notes: &mut Notes, total: &mut Total, id: &str, stars: u8, at: u64) -> Result<(), &'static str> {
    match notes.get(id) {
        Some(old) => unlink(total, old.stars),
        None if notes.len() >= LIMIT => return Err("the ratings are full"),
        None => {}
    }
    notes.insert(id.into(), Note { stars, at });
    total.sum += u64::from(stars);
    total.count += 1;
    Ok(())
}

/// Removes the note of `id`; true when it was there.
pub fn remove(notes: &mut Notes, total: &mut Total, id: &str) -> bool {
    let Some(old) = notes.remove(id) else { return false };
    unlink(total, old.stars);
    true
}

/// The average in stars with one decimal; None without notes.
pub fn average(total: &Total) -> Option<f64> {
    (total.count > 0).then(|| (total.sum as f64 * 5.0 / total.count as f64).round() / 10.0)
}

/// The notes of a user, the latest first.
pub fn mine(notes: &Notes) -> Vec<Mine> {
    let mut list: Vec<Mine> = notes.iter().map(|(id, n)| Mine { id: id.clone(), stars: n.stars, at: n.at }).collect();
    list.sort_by(|a, b| b.at.cmp(&a.at));
    list
}

fn unlink(total: &mut Total, stars: u8) {
    total.sum = total.sum.saturating_sub(u64::from(stars));
    total.count = total.count.saturating_sub(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> String {
        format!("{n:032x}")
    }

    #[test]
    fn the_average_follows_adds_changes_and_removals() {
        let (mut notes, mut total) = (Notes::new(), Total::default());
        set(&mut notes, &mut total, &id(1), 7, 1).unwrap();
        assert_eq!(average(&total), Some(3.5));
        set(&mut notes, &mut total, &id(2), 8, 2).unwrap();
        assert_eq!(average(&total), Some(3.8));
        set(&mut notes, &mut total, &id(1), 3, 3).unwrap();
        assert_eq!(total, Total { sum: 11, count: 2 });
        assert_eq!(average(&total), Some(2.8));
        assert!(remove(&mut notes, &mut total, &id(1)));
        assert_eq!(average(&total), Some(4.0));
        assert!(!remove(&mut notes, &mut total, &id(1)));
        assert!(remove(&mut notes, &mut total, &id(2)));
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
        let (mut notes, mut total) = (Notes::new(), Total::default());
        for n in 0..LIMIT {
            set(&mut notes, &mut total, &id(n), 2, 0).unwrap();
        }
        assert_eq!(set(&mut notes, &mut total, &id(LIMIT), 2, 0), Err("the ratings are full"));
        assert!(set(&mut notes, &mut total, &id(0), 9, 0).is_ok());
        assert_eq!(notes.len(), LIMIT);
        assert_eq!(total.count, LIMIT as u64);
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
