use laravel::db::AnyTransaction;

/// The XMLTV episode number, year and airing flags of a programme, and one programme per channel and start so a
/// guide refresh keeps programme ids (and the timers that point at them).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("DELETE FROM programs WHERE EXISTS (SELECT 1 FROM programs p WHERE p.channel_id = programs.channel_id AND p.start_date = programs.start_date AND p.id < programs.id)").statement().await?;
    tx.schema()
        .alter("programs", |table| {
            table.integer("season_number").nullable();
            table.integer("episode_number").nullable();
            table.integer("production_year").nullable();
            table.boolean("is_repeat").default(false);
            table.boolean("is_live").default(false);
            table.boolean("is_premiere").default(false);
            table.unique(["channel_id", "start_date"]);
        })
        .await
}
