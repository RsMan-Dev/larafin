//! Ids and dates as Jellyfin stores them: its ids are the text it wrote, its dates are strings with seven decimals.

use std::collections::HashMap;

use laravel::db;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// Jellyfin's ids by our `Uuid`, kept as the text it stored (upper-case hyphenated in 10.11).
pub(crate) async fn ids(table: &str) -> laravel::Result<HashMap<Uuid, String>> {
    let ids: Vec<String> = db::table(table).connection("jellyfin").pluck("Id").await?;
    Ok(ids.into_iter().filter_map(|text| Some((Uuid::parse_str(&text).ok()?, text))).collect())
}

pub(crate) fn date(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S%.7f").to_string()
}
