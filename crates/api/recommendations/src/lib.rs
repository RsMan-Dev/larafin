//! The movies' Suggestions tab: the rows of films like the recent and liked ones, and of their people.

mod provider;
mod requests;
mod responses;
mod routes;
mod suggestions;

pub use provider::RecommendationsServiceProvider;
pub use suggestions::index;
