use laravel::crypt::Encrypted;
use laravel::db;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GuideChannel {
    pub id: String,
    pub name: String,
}

/// An XMLTV guide, by URL or by path on the media disk, or a SchedulesDirect account; `channels` lists its channel ids for the mapping screen.
#[model(table = "listing_providers")]
pub struct ListingProvider {
    pub id: Uuid,
    pub kind: String,
    pub path: String,
    pub channels: db::Json<Vec<GuideChannel>>,
    #[serde(skip)]
    pub password: Option<Encrypted<String>>,
    pub username: Option<String>,
    pub listings_id: Option<String>,
    pub zip_code: Option<String>,
    pub country: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
