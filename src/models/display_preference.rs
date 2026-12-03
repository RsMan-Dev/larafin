use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct DisplayPreference {
    pub id: i64,
    pub user_id: Uuid,
    pub key: String,
    pub client: String,
    pub value: Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
