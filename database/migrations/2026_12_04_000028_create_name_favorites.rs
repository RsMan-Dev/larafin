use laravel::db::AnyTransaction;

/// Favorites on persons, genres and studios: they have no row in `items`, so `user_item` cannot hold them.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("name_favorites", |table| {
            table.id();
            table.foreign_uuid("user_id").references("users").cascade_on_delete();
            table.string("name_id");
            table.string("data_key");
            table.timestamps();

            table.unique(["user_id", "name_id"]);
        })
        .await
}
