use laravel::db::AnyTransaction;

/// The airing status a series is given by hand ("Continuing", "Ended", "Unreleased"); null leaves it to the end date.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.string("status").nullable();
    })
    .await
}
