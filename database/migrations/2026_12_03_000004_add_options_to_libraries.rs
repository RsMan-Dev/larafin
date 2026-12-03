use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("libraries", |table| {
        table.json("options").nullable();
    })
    .await
}
