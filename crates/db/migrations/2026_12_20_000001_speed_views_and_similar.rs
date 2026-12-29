use laravel::db::{Driver, Transaction};

/// A library tile reads its latest images from a partial index, not from every episode of the library.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    match tx.driver() {
        Driver::MySql | Driver::MariaDb => return tx.schema().alter("items", |table| {
            table.index(["library_id", "created_at", "id"]);
        }).await,
        // json_contains reparses the json column of every row; jsonb is stored parsed.
        Driver::Postgres => {
            for sql in [
                "ALTER TABLE items ALTER COLUMN tags TYPE jsonb USING tags::jsonb",
                "ALTER TABLE items ALTER COLUMN clean_tags TYPE jsonb USING clean_tags::jsonb",
                "ALTER TABLE items ALTER COLUMN artists TYPE jsonb USING artists::jsonb",
                "ALTER TABLE items ALTER COLUMN album_artist_list TYPE jsonb USING album_artist_list::jsonb",
            ] {
                tx.query(sql).statement().await?;
            }
        }
        Driver::Sqlite => {}
    }
    tx.query("CREATE INDEX items_library_latest_image_index ON items (library_id, created_at DESC, id DESC) WHERE owner_id IS NULL AND images IS NOT NULL").statement().await?;
    Ok(())
}
