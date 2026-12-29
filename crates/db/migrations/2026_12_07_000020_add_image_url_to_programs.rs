use laravel::db::Transaction;

/// The guide's programme icon (XMLTV `<icon src>`), served as the programme's primary image.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("programs", |table| {
        table.string("image_url").nullable();
    }).await
}
