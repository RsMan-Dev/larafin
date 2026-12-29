//! `/Items?SearchTerm` and `/Search/Hints`: items, people, genres and studios ranked together.

mod search;

pub use search::{Candidate, Found, Hit, candidates, items};
