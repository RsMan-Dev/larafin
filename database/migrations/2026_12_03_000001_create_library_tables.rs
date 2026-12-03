use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("devices", |table| {
            table.id();
            table.foreign_uuid("user_id").constrained().cascade_on_delete();
            table.string("access_token").length(64).unique();
            table.string("device_id");
            table.string("device_name");
            table.string("app_name");
            table.string("app_version");
            table.timestamp("last_activity_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("libraries", |table| {
            table.uuid("id").primary();
            table.string("name");
            table.string("kind");
            table.json("paths");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("items", |table| {
            table.uuid("id").primary();
            table.uuid("library_id").nullable().references("libraries").null_on_delete();
            table.uuid("parent_id").nullable().index();
            table.uuid("series_id").nullable().index();
            table.string("kind");
            table.string("name");
            table.string("sort_name");
            table.string("original_title").nullable();
            table.text("overview").nullable();
            table.string("tagline").nullable();
            table.string("path").nullable();
            table.integer("year").nullable();
            table.date("premiere_date").nullable();
            table.date("end_date").nullable();
            table.integer("index_number").nullable();
            table.integer("parent_index_number").nullable();
            table.big_integer("runtime_ticks").nullable();
            table.double("community_rating").nullable();
            table.double("critic_rating").nullable();
            table.string("official_rating").nullable();
            table.big_integer("size").nullable();
            table.json("studios").nullable();
            table.json("tags").nullable();
            table.json("provider_ids").nullable();
            table.json("images").nullable();
            table.json("media").nullable();
            table.timestamps();

            table.index(["parent_id", "index_number"]);
            table.index(["kind", "sort_name"]);
        })
        .await?;

    tx.schema()
        .create("genres", |table| {
            table.uuid("id").primary();
            table.string("name").unique();
        })
        .await?;

    tx.schema()
        .create("genre_item", |table| {
            table.foreign_uuid("genre_id").references("genres").cascade_on_delete();
            table.foreign_uuid("item_id").references("items").cascade_on_delete();

            table.unique(["genre_id", "item_id"]);
        })
        .await?;

    tx.schema()
        .create("people", |table| {
            table.uuid("id").primary();
            table.string("name").index();
            table.json("images").nullable();
            table.json("provider_ids").nullable();
        })
        .await?;

    tx.schema()
        .create("item_person", |table| {
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.foreign_uuid("person_id").references("people").cascade_on_delete();
            table.string("kind");
            table.string("role").nullable();
            table.integer("position").default(0);

            table.index(["person_id"]);
        })
        .await?;

    tx.schema()
        .create("user_item", |table| {
            table.id();
            table.foreign_uuid("user_id").references("users").cascade_on_delete();
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.boolean("played").default(false);
            table.integer("play_count").default(0);
            table.big_integer("position_ticks").default(0);
            table.boolean("is_favorite").default(false);
            table.timestamp("last_played_at").nullable();
            table.integer("audio_stream_index").nullable();
            table.integer("subtitle_stream_index").nullable();
            table.timestamps();

            table.unique(["user_id", "item_id"]);
        })
        .await
}
