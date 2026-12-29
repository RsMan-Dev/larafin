use laravel::db::Transaction;

/// Saving settings never wrote `:enabled`: an extension configured that way without it is on, as its admin left it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::ExtensionValue::keep_configured_enabled(tx).await
}
