use laravel::db::AnyTransaction;

/// Tuners and their channels, the XMLTV listing providers, and the programmes of each channel.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tuner_hosts", |table| {
            table.uuid("id").primary();
            table.string("kind");
            table.text("url");
            table.string("friendly_name").nullable();
            table.integer("tuner_count");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("listing_providers", |table| {
            table.uuid("id").primary();
            table.string("kind");
            table.text("path");
            table.json("channels");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("channels", |table| {
            table.uuid("id").primary();
            table.uuid("tuner_host_id").references("tuner_hosts").cascade_on_delete();
            table.text("stream_url");
            table.string("tvg_id").nullable();
            table.string("guide_id").nullable();
            table.string("name");
            table.string("number").nullable();
            table.text("logo").nullable();
            table.string("group_title").nullable();
            table.timestamps();

            table.unique(["tuner_host_id", "stream_url"]);
        })
        .await?;

    tx.schema()
        .create("programs", |table| {
            table.uuid("id").primary();
            table.uuid("channel_id").references("channels").cascade_on_delete();
            table.string("title");
            table.string("episode_title").nullable();
            table.text("overview").nullable();
            table.timestamp("start_date");
            table.timestamp("end_date");
            table.json("categories");
            table.boolean("is_movie").default(false);
            table.boolean("is_series").default(false);
            table.boolean("is_news").default(false);
            table.boolean("is_sports").default(false);
            table.boolean("is_kids").default(false);

            table.index(["channel_id", "start_date"]);
        })
        .await
}
