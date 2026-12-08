use laravel::db::AnyTransaction;

/// Playback positions in milliseconds: whole seconds lost the half seconds clients report.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for table in ["user_item", "series_progress"] {
        tx.schema().alter(table, |t| {
            t.big_integer("position_ms").default(0);
        }).await?;
        let copy = if table == "user_item" { "UPDATE user_item SET position_ms = position_seconds * 1000" } else { "UPDATE series_progress SET position_ms = position_seconds * 1000" };
        tx.query(copy).statement().await?;
        tx.schema().alter(table, |t| {
            t.drop_column("position_seconds");
        }).await?;
    }
    Ok(())
}
