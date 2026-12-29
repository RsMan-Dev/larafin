//! The response of the suggestions request: one row of items, with the reason it was suggested.

use larafin_item_resources::ItemResource;
use serde::Serialize;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Recommendation {
    pub(crate) items: Vec<ItemResource>,
    pub(crate) recommendation_type: &'static str,
    pub(crate) baseline_item_name: String,
    pub(crate) category_id: String,
}
