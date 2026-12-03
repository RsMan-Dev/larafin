use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("collection_item", |table| {
            table.foreign_uuid("collection_id").references("items").cascade_on_delete();
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.unique(["collection_id", "item_id"]);
        })
        .await
}
