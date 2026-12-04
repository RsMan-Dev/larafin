use laravel::db::AnyTransaction;

/// The guide's programme icon (XMLTV `<icon src>`), served as the programme's primary image.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("programs", |table| {
        table.string("image_url").nullable();
    }).await
}
