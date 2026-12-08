use laravel::db::Transaction;

/// The airing status a series is given by hand ("Continuing", "Ended", "Unreleased"); null leaves it to the end date.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.string("status").nullable();
    })
    .await
}
