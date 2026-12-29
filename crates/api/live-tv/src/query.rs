//! The query strings several Live TV routes read: the id of a delete or the provider of a mapping list, and a limit.

/// The `id` of a delete, or the `providerId` of a mapping list.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub(crate) id: Option<String>,
    pub(crate) provider_id: Option<String>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Limit {
    limit: Option<u64>,
}
