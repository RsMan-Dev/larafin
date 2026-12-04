use laravel::db::{AnyTransaction, Driver};

/// Jellyfin sorts in SQLite, which compares text byte by byte; Postgres would follow the database's locale
/// (spaces and punctuation skipped, accents folded), so the names lists sort by get the byte-wise "C" collation.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Postgres {
        return Ok(());
    }
    for sql in [
        r#"ALTER TABLE items ALTER COLUMN sort_name TYPE text COLLATE "C""#,
        r#"ALTER TABLE people ALTER COLUMN sort_name TYPE text COLLATE "C""#,
        r#"ALTER TABLE genres ALTER COLUMN name TYPE text COLLATE "C""#,
        // A changed column type loses its statistics; without them the planner leaves the sort_name indexes.
        "ANALYZE items",
        "ANALYZE people",
        "ANALYZE genres",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
