use laravel::model::model;
use laravel::str::Uuid;

/// An intro, credits, recap... of an item, as an extension detected it; positions in 100 ns ticks.
/// Serialized as Jellyfin's `MediaSegmentDto`.
#[model]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSegment {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    #[schemars(with = "String")]
    pub id: Uuid,
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    #[schemars(with = "String")]
    pub item_id: Uuid,
    #[serde(skip)]
    pub extension: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub start_ticks: i64,
    pub end_ticks: i64,
}
