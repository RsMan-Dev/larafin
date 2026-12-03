use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.boolean("open_access").default(false);
    })
    .await?;

    tx.schema()
        .create("playlist_entries", |table| {
            table.uuid("id").primary();
            table.foreign_uuid("playlist_id").references("items").cascade_on_delete();
            table.foreign_uuid("item_id").references("items").cascade_on_delete();
            table.integer("position");
        })
        .await?;

    tx.schema()
        .create("playlist_users", |table| {
            table.foreign_uuid("playlist_id").references("items").cascade_on_delete();
            table.foreign_uuid("user_id").references("users").cascade_on_delete();
            table.boolean("can_edit").default(false);
            table.boolean("is_owner").default(false);
            table.unique(["playlist_id", "user_id"]);
        })
        .await
}
