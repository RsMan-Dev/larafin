//! Localization endpoints of Jellyfin 12.4: the tables are in `larafin-localization`, the rating country comes from the server's settings and the caller's sign-in.

use laravel::prelude::*;

use larafin_db::User;
use larafin_json::Json;
use larafin_localization::{Country, Culture, LocalizationOption, ParentalRating};

/// Open during the first-run wizard, then to any signed-in user, as Jellyfin's `FirstTimeSetupOrDefault`.
pub(crate) async fn open(request: &Request) -> laravel::Result<()> {
    if User::query().count().await? == 0 || larafin_accounts::user_of(request).await?.is_some() {
        return Ok(());
    }
    Err(laravel::abort(401))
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
    Ok(Json(larafin_localization::ratings(&laravel::resolve::<larafin_preferences::Preferences>().await?.rating_country().await?)))
}

/// `GET /Localization/Options`
pub async fn options(request: Request) -> laravel::Result<Json<&'static Vec<LocalizationOption>>> {
    open(&request).await?;
    Ok(Json(larafin_localization::options()))
}
