use laravel::db::{Driver, Transaction};

/// The tags and studios of each item, one row per value: Similar counts shared values with an index lookup.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("item_values", |table| {
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.string("kind");
            table.string("value");

            table.index(["kind", "value", "item_id"]);
            table.index(["item_id"]);
        })
        .await?;
    match tx.driver() {
        Driver::Postgres => {
            tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'tag', e.value FROM items, jsonb_array_elements_text(items.tags::jsonb) AS e(value) WHERE jsonb_typeof(items.tags::jsonb) = 'array'").statement().await?;
            tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'studio', e.value FROM items, jsonb_array_elements_text(items.studios::jsonb) AS e(value) WHERE jsonb_typeof(items.studios::jsonb) = 'array'").statement().await?;
        }
        Driver::Sqlite => {
            tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'tag', e.value FROM items, json_each(items.tags) AS e WHERE e.type = 'text'").statement().await?;
            tx.query("INSERT INTO item_values (item_id, kind, value) SELECT items.id, 'studio', e.value FROM items, json_each(items.studios) AS e WHERE e.type = 'text'").statement().await?;
        }
        Driver::MySql | Driver::MariaDb => {}
    }
    Ok(())
}
