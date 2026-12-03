use laravel::model::{BelongsTo, BelongsToMany, join_row, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::{Genre, Library, Person};

#[model]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    pub id: Uuid,
    #[serde(skip)]
    pub library_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    #[serde(rename = "Type")]
    pub kind: String,
    pub name: String,
    pub sort_name: String,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    #[serde(skip)]
    pub tagline: Option<String>,
    #[serde(skip)]
    pub path: Option<String>,
    #[serde(rename = "ProductionYear")]
    pub year: Option<i32>,
    pub premiere_date: Option<Date>,
    pub end_date: Option<Date>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    #[serde(rename = "RunTimeTicks")]
    pub runtime_ticks: Option<i64>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub official_rating: Option<String>,
    pub size: Option<i64>,
    #[serde(skip)]
    pub studios: Option<serde_json::Value>,
    pub tags: Option<serde_json::Value>,
    pub provider_ids: Option<serde_json::Value>,
    #[serde(skip)]
    pub images: Option<serde_json::Value>,
    #[serde(skip)]
    pub media: Option<serde_json::Value>,
    #[serde(rename = "DateCreated")]
    pub created_at: Timestamp,
    #[serde(skip)]
    pub updated_at: Timestamp,

    #[belongs_to]
    pub library: BelongsTo<Option<Library>>,
    #[belongs_to_many]
    pub genres: BelongsToMany<Genre>,
    #[belongs_to_many]
    pub people: BelongsToMany<Person, ItemPerson>,
}

#[join_row]
pub struct ItemPerson {
    pub kind: String,
    pub role: Option<String>,
    #[default]
    pub position: i32,
}
