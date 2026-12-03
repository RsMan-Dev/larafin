use laravel::model::{HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Item;

#[model]
pub struct Library {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub paths: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub items: HasMany<Item>,
}
