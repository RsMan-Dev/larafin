use laravel::model::model;
use laravel::time::Timestamp;

/// One entry of an extension's own store; keys starting with `:` are the host's (settings, enabled).
#[model]
pub struct ExtensionValue {
    pub id: i64,
    pub extension: String,
    pub key: String,
    pub value: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
