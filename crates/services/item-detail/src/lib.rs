//! `GET /items/{id}`: the detail of an item, a library, a person or a year.

mod show;

pub use show::{Detail, show};
