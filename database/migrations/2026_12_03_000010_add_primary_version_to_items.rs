use laravel::db::AnyTransaction;

/// Another file of the same movie or episode, merged as one of its versions.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.uuid("primary_version_id").nullable().index();
    })
    .await
}
