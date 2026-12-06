use laravel::db::AnyTransaction;

/// The rule defaults of series timers live in `SeriesTimerInput`, so the columns keep no `default`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("series_timers", |table| {
            table.boolean("record_any_channel").change();
            table.boolean("record_new_only").change();
            table.boolean("record_any_time").change();
            table.boolean("skip_episodes_in_library").change();
            table.integer("pre_padding_seconds").change();
            table.integer("post_padding_seconds").change();
            table.integer("keep_up_to").change();
            table.integer("priority").change();
            table.string("keep_until").change();
        })
        .await
}
