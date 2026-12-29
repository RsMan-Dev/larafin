//! The write-back into Jellyfin's database: every table in one transaction, so a failure leaves Jellyfin's database as it was.

use laravel::db;

use crate::convert::ids;

#[derive(Debug, Default)]
pub struct Counts {
    pub updated: u64,
    pub inserted: u64,
    pub skipped: u64,
    pub users: u64,
    pub api_keys: u64,
    pub display_preferences: u64,
    pub locks: u64,
    pub metadata: u64,
}

pub async fn run() -> laravel::Result<Counts> {
    // All or nothing: an export failing halfway would leave Jellyfin's database half rewritten.
    db::connection("jellyfin")?.transaction(async |_| write().await).await
}

async fn write() -> laravel::Result<Counts> {
    let mut counts = Counts { users: crate::accounts::users().await?, api_keys: crate::accounts::api_keys().await?, display_preferences: crate::display_preferences::display_preferences().await?, ..Counts::default() };
    let (users, items) = (ids("Users").await?, ids("BaseItems").await?);
    crate::user_data::write(&users, &items, &mut counts).await?;
    counts.locks = crate::locks::write(&items).await?;
    counts.metadata = crate::metadata::write(&items).await?;
    Ok(counts)
}
