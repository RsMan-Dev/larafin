use laravel::db::AnyTransaction;

/// A Jellyfin hash of each password beside Laravel's, so the accounts can go back to Jellyfin.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("users", |t| {
        t.string("jellyfin_password").nullable();
    }).await?;
    tx.query("UPDATE users SET jellyfin_password = password WHERE password LIKE '$PBKDF2%'").statement().await?;
    Ok(())
}
