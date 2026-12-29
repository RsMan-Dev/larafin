//! The external ids other parts of the server declare: a link for each item that carries one.

/// An id an item may carry (`key` among its provider ids) and the page it links to, `{id}` in its `url`.
#[derive(Clone)]
pub struct ExternalId {
    pub key: String,
    pub name: String,
    pub url: String,
    /// The kinds of item it is for; empty: all.
    pub types: Vec<String>,
}

/// Who declares external ids: the extensions, which this crate does not know.
pub trait ExternalIds: Send + Sync {
    fn declared(&self) -> Vec<ExternalId>;
}
