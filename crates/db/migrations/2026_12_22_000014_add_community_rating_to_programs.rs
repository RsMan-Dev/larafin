use laravel::db::Transaction;

/// The guide's star rating as Jellyfin's `CommunityRating`, on the 0-10 scale.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("programs", |table| {
        table.double("community_rating").nullable();
    })
    .await
}
