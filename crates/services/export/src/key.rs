//! The export key: the one API key `jellyfin:export --server` signs in with, made by the database run while Jellyfin has no library.

use laravel::db::{self, col, values};

use crate::convert::date;

pub(crate) const KEY_NAME: &str = "larafin-export";

/// The key the running step signs in with, made only while Jellyfin has no library: the last database run leaves none.
pub(crate) async fn grant() -> laravel::Result<()> {
    let jellyfin = |t: &str| db::table(t).connection("jellyfin");
    jellyfin("ApiKeys").filter(col("Name").eq(KEY_NAME)).delete().await?;
    if jellyfin("BaseItems").filter(col("Type").ends_with("CollectionFolder")).exists().await? {
        return Ok(());
    }
    let now = date(laravel::now().timestamp());
    let token = laravel::str::uuid().simple().to_string();
    jellyfin("ApiKeys").insert(values! { DateCreated: now.clone(), DateLastActivity: now, Name: KEY_NAME, AccessToken: token }).await?;
    Ok(())
}
