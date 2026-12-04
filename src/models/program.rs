use laravel::db;
use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Channel;

/// A programme of a channel, with the category flags the guide filters on.
#[model(table = "programs")]
pub struct Program {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub title: String,
    pub episode_title: Option<String>,
    pub overview: Option<String>,
    pub start_date: Timestamp,
    pub end_date: Timestamp,
    pub categories: db::Json<Vec<String>>,
    pub is_movie: bool,
    pub is_series: bool,
    pub is_news: bool,
    pub is_sports: bool,
    pub is_kids: bool,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub production_year: Option<i32>,
    #[default]
    pub is_repeat: bool,
    #[default]
    pub is_live: bool,
    #[default]
    pub is_premiere: bool,
    /// The guide's `<icon src>`: a web address, or a path on the media disk.
    pub image_url: Option<String>,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}
