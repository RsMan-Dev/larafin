use laravel::db;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::jellyfin::live_tv::xmltv::GuideChannel;

/// An XMLTV guide, by URL or by path on the media disk; `channels` lists its channel ids for the mapping screen.
#[model(table = "listing_providers")]
pub struct ListingProvider {
    pub id: Uuid,
    pub kind: String,
    pub path: String,
    pub channels: db::Json<Vec<GuideChannel>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
