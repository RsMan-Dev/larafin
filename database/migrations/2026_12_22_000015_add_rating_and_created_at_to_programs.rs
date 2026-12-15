use laravel::db::Transaction;

/// The guide's content rating (XMLTV `<rating>`) and when the programme was first guided, as Jellyfin's `OfficialRating` and `DateCreated`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("programs", |table| {
        table.string("official_rating").nullable();
        table.timestamp("created_at").nullable();
    })
    .await
}
