use laravel::model::{BelongsTo, BelongsToMany, join_row, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::{Genre, Library, Person};

#[model]
pub struct Item {
    pub id: Uuid,
    pub library_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    pub sort_name: String,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    #[serde(skip)]
    pub path: Option<String>,
    pub year: Option<i32>,
    pub premiere_date: Option<Date>,
    pub end_date: Option<Date>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub runtime_seconds: Option<i32>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub official_rating: Option<String>,
    pub size: Option<i64>,
    pub studios: Option<serde_json::Value>,
    pub tags: Option<serde_json::Value>,
    pub provider_ids: Option<serde_json::Value>,
    #[serde(skip)]
    pub images: Option<serde_json::Value>,
    #[serde(skip)]
    pub media: Option<serde_json::Value>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub library: BelongsTo<Option<Library>>,
    #[belongs_to_many]
    pub genres: BelongsToMany<Genre>,
    #[belongs_to_many]
    pub people: BelongsToMany<Person, ItemPerson>,
    /// A BoxSet's movies.
    #[belongs_to_many(table = "collection_item", foreign_join_key = "collection_id", related_join_key = "item_id")]
    pub members: BelongsToMany<Item>,
}

#[join_row]
pub struct ItemPerson {
    pub kind: String,
    pub role: Option<String>,
    #[default]
    pub position: i32,
}
