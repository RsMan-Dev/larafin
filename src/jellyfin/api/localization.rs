//! Localization endpoints of Jellyfin 12.4: the tables are in `larafin-localization`, the rating country comes from the server's settings and the caller's sign-in.

use laravel::prelude::*;
use larafin_json::Json;
use larafin_localization::{Country, Culture, LocalizationOption, ParentalRating};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::models::User;

/// The server's `MetadataCountryCode`, which picks the parental rating system.
pub const COUNTRY_KEY: &str = "jellyfin:country";

/// Open during the first-run wizard, then to any signed-in user, as Jellyfin's `FirstTimeSetupOrDefault`.
async fn open(request: &Request) -> laravel::Result<()> {
    if User::query().count().await? == 0 || crate::jellyfin::auth::user_of(request).await?.is_some() {
        return Ok(());
    }
    Err(laravel::abort(401))
}

/// Kept in process memory until the system section is saved.
async fn country() -> laravel::Result<String> {
    laravel::cache::store("memory")?
        .remember(COUNTRY_KEY, 1.days(), || async {
            let system = dashboard::section("system", laravel::config().section::<Server>()).await?;
            Ok(system["MetadataCountryCode"].as_str().unwrap_or("US").to_lowercase())
        })
        .await
}

/// The editor's ratings (of the server's country), countries and cultures.
pub async fn lists() -> laravel::Result<(&'static Vec<ParentalRating>, &'static Vec<Country>, &'static Vec<Culture>)> {
    Ok((larafin_localization::ratings(&country().await?), larafin_localization::countries(), larafin_localization::cultures()))
}

/// `GET /Localization/Cultures`
pub async fn cultures(request: Request) -> laravel::Result<Json<&'static Vec<Culture>>> {
    open(&request).await?;
    Ok(Json(larafin_localization::cultures()))
}

/// `GET /Localization/Countries`
pub async fn countries(request: Request) -> laravel::Result<Json<&'static Vec<Country>>> {
    open(&request).await?;
    Ok(Json(larafin_localization::countries()))
}

/// `GET /Localization/ParentalRatings`
pub async fn parental_ratings(request: Request) -> laravel::Result<Json<&'static Vec<ParentalRating>>> {
    open(&request).await?;
    Ok(Json(larafin_localization::ratings(&country().await?)))
}

/// `GET /Localization/Options`
pub async fn options(request: Request) -> laravel::Result<Json<&'static Vec<LocalizationOption>>> {
    open(&request).await?;
    Ok(Json(larafin_localization::options()))
}

/// The server's rating country, as `MetadataCountryCode`.
pub async fn rating_country() -> laravel::Result<String> {
    country().await
}
