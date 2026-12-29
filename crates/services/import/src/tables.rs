//! Reads of Jellyfin's tables and writes of ours, in batches.

use laravel::db::{self, Values};

const BATCH: usize = 500;

pub(crate) async fn read<T: db::FromRow>(table: &str) -> laravel::Result<Vec<T>> {
    db::table(table).connection("jellyfin").get().await
}

pub(crate) async fn write(table: &str, rows: Vec<Values>) -> laravel::Result<()> {
    for batch in rows.chunks(BATCH) {
        db::table(table).insert(batch.to_vec()).await?;
    }
    Ok(())
}
