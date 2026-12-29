//! The paging of the name lists: the request's paging and name search, read from the same query string as `ItemQuery`.

/// Paging and the name search, read from the same query string as `ItemQuery`.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
pub struct Paging {
    pub search_term: Option<String>,
    #[serde(default)]
    pub start_index: u64,
    pub limit: Option<u64>,
    pub name_starts_with: Option<String>,
    pub name_less_than: Option<String>,
    pub name_starts_with_or_greater: Option<String>,
    pub parent_id: Option<String>,
}

impl Paging {
    /// The first `limit` entries.
    pub fn first(limit: u64) -> Self {
        Paging { limit: Some(limit), ..Default::default() }
    }
}
