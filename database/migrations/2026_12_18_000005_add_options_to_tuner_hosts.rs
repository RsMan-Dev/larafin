use laravel::db::Transaction;

/// The options of Jellyfin's `TunerHostInfo` beyond the address, with its defaults.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("tuner_hosts", |table| {
        table.boolean("import_favorites_only").default(false);
        table.boolean("allow_hw_transcoding").default(true);
        table.boolean("allow_fmp4_transcoding_container").default(false);
        table.boolean("allow_stream_sharing").default(true);
        table.integer("fallback_max_streaming_bitrate").default(30_000_000);
        table.boolean("enable_stream_looping").default(false);
        table.text("user_agent").nullable();
        table.boolean("ignore_dts").default(true);
        table.boolean("read_at_native_framerate").default(false);
    })
    .await
}
