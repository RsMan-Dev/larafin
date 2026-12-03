use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("activities", |table| {
            table.id();
            table.string("name");
            table.string("kind");
            table.foreign_uuid("user_id").nullable().references("users").null_on_delete();
            table.foreign_uuid("item_id").nullable().references("items").null_on_delete();
            table.timestamps();
        })
        .await
}
