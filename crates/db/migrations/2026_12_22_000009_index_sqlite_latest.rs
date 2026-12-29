use laravel::db::{Driver, Transaction};

/// SQLite sorts the latest items of a library that is neither movies nor shows (created_at, sort_name, year, as
/// Jellyfin) with a temp B-tree over every item: this index is read in that order instead.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() == Driver::Sqlite {
        tx.query("CREATE INDEX items_created_at_sort_name_year_index ON items (created_at, sort_name, year)").statement().await?;
    }
    Ok(())
}
