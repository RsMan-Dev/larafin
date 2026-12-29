//! The query strings of the collection requests.

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CollectionQuery {
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) ids: String,
    #[serde(default)]
    pub(crate) is_locked: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
}
