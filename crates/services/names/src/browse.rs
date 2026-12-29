//! The names Jellyfin lists by name rather than by id: artists, genres, studios and persons, with their counts, favorites and similar items.
//!
//! Each responsibility is a module of its own; the names here are what the crate's API and its other modules use.

mod artists;
mod counts;
mod detail;
mod favorites;
mod genres;
mod named;
mod paging;
mod similar;
mod tags;

pub use artists::artist;
pub use counts::{NameCounts, Tally, episodes_per_series, scoped};
pub use detail::{NameDetail, name_detail};
pub use favorites::favorite_names;
pub use genres::{genre, genre_counts, genre_of, tagging};
pub use named::{Named, PersonView, name_key, name_user_data};
pub use paging::Paging;
pub use similar::{SimilarQuery, ranked, similar};
pub use tags::distinct_tags;
