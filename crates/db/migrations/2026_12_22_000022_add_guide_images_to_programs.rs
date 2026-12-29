use laravel::db::Transaction;

/// The guide's thumb, backdrop and logo beside the primary image (`image_url`), as Jellyfin's ProgramInfo keeps them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("programs", |table| {
        table.text("thumb_image_url").nullable();
        table.text("backdrop_image_url").nullable();
        table.text("logo_image_url").nullable();
    })
    .await
}
