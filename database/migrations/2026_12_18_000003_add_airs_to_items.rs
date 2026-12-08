use laravel::db::AnyTransaction;

/// Where a special airs in its series' aired order, from the episode NFO; null for every other item.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("airs_before_season").nullable();
        table.integer("airs_after_season").nullable();
        table.integer("airs_before_episode").nullable();
    })
    .await
}
