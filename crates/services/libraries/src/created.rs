//! The id a new collection or playlist answers with.

use serde::Serialize;

/// The id of a new collection or playlist.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Created {
    pub id: String,
}
