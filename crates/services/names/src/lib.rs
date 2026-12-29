//! services/names

mod browse;
mod extras;
mod person_resource;

pub use browse::{NameCounts, NameDetail, Named, Paging, PersonView, SimilarQuery, Tally, artist, distinct_tags, episodes_per_series, favorite_names, genre, genre_counts, genre_of, name_detail, name_key, name_user_data, ranked, scoped, similar, tagging};
pub use person_resource::PersonResource;
pub use extras::{visible_year, year, year_resource, years};
