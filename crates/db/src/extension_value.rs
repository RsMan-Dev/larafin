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

impl ExtensionValue {
    /// The migration that turns on the extensions an admin configured before `:enabled` was written on save.
    pub async fn keep_configured_enabled(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
        let insert = if tx.driver() == laravel::db::Driver::Postgres { "INSERT INTO extension_values (extension, key, value, created_at, updated_at) VALUES ($1, ':enabled', $2, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)" } else { "INSERT INTO extension_values (extension, key, value, created_at, updated_at) VALUES (?, ':enabled', ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)" };
        for row in tx.query("SELECT extension FROM extension_values WHERE key = ':settings' AND extension NOT IN (SELECT extension FROM extension_values WHERE key = ':enabled')").select().await? {
            let extension: String = row.try_get("extension")?;
            tx.query(insert).bind(extension).bind(b"1".to_vec()).statement().await?;
        }
        Ok(())
    }
}
