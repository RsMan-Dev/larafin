//! The query string of the suggestions request.

use larafin_defaults::defaults;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationQuery {
    pub(crate) parent_id: Option<String>,
    #[serde(default = "defaults::size::<5>")]
    pub(crate) category_limit: usize,
    #[serde(default = "defaults::size::<8>")]
    pub(crate) item_limit: usize,
}
