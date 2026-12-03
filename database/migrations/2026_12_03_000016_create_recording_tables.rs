use laravel::db::AnyTransaction;

/// Series timers, the timers booked for their programmes, and the recordings the timers write.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("series_timers", |table| {
            table.uuid("id").primary();
            table.uuid("channel_id").nullable().references("channels").null_on_delete();
            table.string("name");
            table.boolean("record_any_channel").default(false);
            table.boolean("record_new_only").default(false);
            table.json("days");
            table.integer("pre_padding_seconds").default(0);
            table.integer("post_padding_seconds").default(0);
            table.integer("keep_up_to").default(0);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("timers", |table| {
            table.uuid("id").primary();
            table.uuid("channel_id").references("channels").cascade_on_delete();
            table.uuid("program_id").nullable().references("programs").null_on_delete();
            table.uuid("series_timer_id").nullable().references("series_timers").null_on_delete();
            table.string("name");
            table.timestamp("start_date");
            table.timestamp("end_date");
            table.integer("pre_padding_seconds").default(0);
            table.integer("post_padding_seconds").default(0);
            table.string("status");
            table.timestamps();

            table.index(["series_timer_id", "program_id"]);
            table.index(["status", "start_date"]);
        })
        .await?;

    tx.schema()
        .create("recordings", |table| {
            table.uuid("id").primary();
            table.uuid("timer_id").nullable().references("timers").null_on_delete();
            table.uuid("series_timer_id").nullable().references("series_timers").null_on_delete();
            table.uuid("channel_id").nullable().references("channels").null_on_delete();
            table.string("name");
            table.string("episode_title").nullable();
            table.text("overview").nullable();
            table.string("path");
            table.timestamp("start_date");
            table.timestamp("end_date");
            table.string("status");
            table.timestamps();
        })
        .await
}
