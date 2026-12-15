use laravel::db;
use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Channel;

/// Jellyfin leaves the programme flags out when they are false.
fn not(flag: &bool) -> bool {
    !flag
}

/// A programme of a channel, with the category flags the guide filters on.
#[larafin_macros::extend_serialize]
#[model(table = "programs")]
#[serde(rename_all = "PascalCase")]
pub struct Program {
    #[serde(skip_serializing)]
    pub id: Uuid,
    #[serde(skip_serializing)]
    pub channel_id: Uuid,
    #[serde(skip_serializing)]
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(skip_serializing)]
    pub start_date: Timestamp,
    #[serde(skip_serializing)]
    pub end_date: Timestamp,
    #[serde(skip_serializing)]
    pub categories: db::Json<Vec<String>>,
    #[serde(skip_serializing_if = "not")]
    pub is_movie: bool,
    #[serde(skip_serializing_if = "not")]
    pub is_series: bool,
    #[serde(skip_serializing_if = "not")]
    pub is_news: bool,
    #[serde(skip_serializing_if = "not")]
    pub is_sports: bool,
    #[serde(skip_serializing_if = "not")]
    pub is_kids: bool,
    #[serde(rename = "ParentIndexNumber", skip_serializing_if = "Option::is_none")]
    pub season_number: Option<i32>,
    #[serde(rename = "IndexNumber", skip_serializing_if = "Option::is_none")]
    pub episode_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_year: Option<i32>,
    #[default]
    #[serde(skip_serializing_if = "not")]
    pub is_repeat: bool,
    #[default]
    #[serde(skip_serializing_if = "not")]
    pub is_live: bool,
    #[default]
    #[serde(skip_serializing_if = "not")]
    pub is_premiere: bool,
    /// The guide's `<icon src>`: a web address, or a path on the media disk.
    #[serde(skip_serializing)]
    pub image_url: Option<String>,
    #[serde(skip_serializing)]
    pub thumb_image_url: Option<String>,
    #[serde(skip_serializing)]
    pub backdrop_image_url: Option<String>,
    #[serde(skip_serializing)]
    pub logo_image_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_rating: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub community_rating: Option<f64>,
    #[serde(skip_serializing)]
    pub created_at: Option<Timestamp>,

    #[belongs_to]
    #[serde(skip)]
    pub channel: BelongsTo<Channel>,
}
