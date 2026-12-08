use laravel::db::AnyTransaction;

/// What a scan changed, waiting for the server to tell the open sessions: a queue worker has no socket.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("library_notices", |table| {
            table.id();
            table.uuid("library_id");
            table.json("added");
            table.json("updated");
            table.json("removed");
            table.timestamps();
        })
        .await?;
    Ok(())
}
