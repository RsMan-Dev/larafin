use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct Device {
    pub id: i64,
    pub user_id: Uuid,
    #[serde(skip)]
    pub access_token: String,
    pub device_id: String,
    pub device_name: String,
    pub app_name: String,
    pub app_version: String,
    #[serde(skip)]
    pub api_key: Option<Encrypted<String>>,
    pub last_activity_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}
