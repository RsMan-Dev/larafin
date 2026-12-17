use laravel::db::Transaction;

/// Jellyfin's 0-to-10 rating; the rows that only had a thumb keep it as 10 (liked) or 1 (disliked).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("user_item", |table| {
        table.double("rating").nullable();
    })
    .await?;
    tx.query("UPDATE user_item SET rating = CASE WHEN likes THEN 10 ELSE 1 END WHERE likes IS NOT NULL").statement().await?;
    Ok(())
}
