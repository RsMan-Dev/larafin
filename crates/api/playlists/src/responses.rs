//! The responses of the playlist requests: a playlist's sharing and item ids, and an entry's item with its playlist item id.

use larafin_db::PlaylistUser;
use larafin_item_resources::{ItemResource, extends};
use serde::Serialize;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PlaylistDetail {
    pub(crate) open_access: bool,
    pub(crate) shares: Vec<PlaylistUser>,
    pub(crate) item_ids: Vec<String>,
}

/// An item with the id of its entry in the playlist.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct EntryResource {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<ItemResource>")]
    pub(crate) item: ItemResource,
    pub(crate) playlist_item_id: String,
}
