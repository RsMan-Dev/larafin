use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::User;

#[larafin_macros::extend_serialize]
#[model]
#[serde(rename_all = "PascalCase")]
pub struct Device {
    #[serde(skip_serializing)]
    pub id: i64,
    #[serde(skip_serializing)]
    pub user_id: Uuid,
    #[serde(skip)]
    pub access_token: String,
    #[serde(rename = "Id")]
    pub device_id: String,
    #[serde(rename = "Name")]
    pub device_name: String,
    pub app_name: String,
    pub app_version: String,
    #[serde(skip)]
    pub api_key: Option<Encrypted<String>>,
    #[serde(skip_serializing)]
    pub last_activity_at: Option<Timestamp>,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,

    #[belongs_to]
    #[serde(skip)]
    pub user: BelongsTo<User>,
}
