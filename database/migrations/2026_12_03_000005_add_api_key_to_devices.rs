use laravel::db::AnyTransaction;

/// An API key is a device row; the key itself is kept encrypted so the dashboard can show it again.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("devices", |table| {
        table.text("api_key").nullable();
    })
    .await
}
