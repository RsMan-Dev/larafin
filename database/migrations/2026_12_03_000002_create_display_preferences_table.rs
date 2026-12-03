use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("display_preferences", |table| {
            table.id();
            table.foreign_uuid("user_id").constrained().cascade_on_delete();
            table.string("key");
            table.string("client");
            table.json("value");
            table.timestamps();
            table.unique(["user_id", "key", "client"]);
        })
        .await
}
