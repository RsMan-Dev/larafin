//! A JSON response serialized within a view: the `Scope` a `#[serialize_extension]` view implements, and the response that gives it.

mod scoped;

pub use scoped::{Scope, Scoped};
