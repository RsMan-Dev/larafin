//! The OpenAPI description of the routes whose handlers are wrapped in `api`, until laravel-rust describes its routes itself.

mod document;
mod extractors;

pub use document::{Describe, Input, Output, api, spec};
pub use extractors::UseApi;
