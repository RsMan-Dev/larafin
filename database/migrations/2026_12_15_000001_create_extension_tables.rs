use laravel::db::AnyTransaction;

/// Each extension's key-value store, and the media segments extensions detect.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("extension_values", |table| {
            table.id();
            table.string("extension");
            table.string("key");
            table.binary("value");
            table.timestamps();
            table.unique(["extension", "key"]);
        })
        .await?;
    tx.schema()
        .create("media_segments", |table| {
            table.uuid("id").primary();
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.string("extension");
            table.string("kind");
            table.big_integer("start_ticks");
            table.big_integer("end_ticks");
            table.index(["item_id"]);
        })
        .await?;
    Ok(())
}
