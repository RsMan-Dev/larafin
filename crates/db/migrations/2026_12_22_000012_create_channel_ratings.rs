use laravel::db::Transaction;

/// Likes and dislikes on channels: a channel has no `items` row, so `user_item` cannot hold them, as for `name_favorites`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("channel_ratings", |table| {
            table.id();
            table.foreign_uuid("user_id").references("users").cascade_on_delete();
            table.string("channel_id");
            table.boolean("likes");
            table.timestamps();

            table.unique(["user_id", "channel_id"]);
        })
        .await
}
