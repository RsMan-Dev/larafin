use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("libraries", |table| {
        table.json("options").nullable();
    })
    .await
}
