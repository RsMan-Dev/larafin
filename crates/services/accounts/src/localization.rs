//! Localization endpoints of Jellyfin 12.4: the tables are in `larafin-localization`, the rating country comes from the server's settings and the caller's sign-in.

use larafin_localization::{Country, Culture, ParentalRating};

/// The editor's ratings (of the server's country), countries and cultures.
pub async fn lists() -> laravel::Result<(&'static Vec<ParentalRating>, &'static Vec<Country>, &'static Vec<Culture>)> {
    Ok((larafin_localization::ratings(&laravel::resolve::<larafin_preferences::Preferences>().await?.rating_country().await?), larafin_localization::countries(), larafin_localization::cultures()))
}
