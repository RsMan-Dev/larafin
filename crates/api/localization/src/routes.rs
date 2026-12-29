use laravel::prelude::*;

use larafin_openapi::api;

use crate::{countries, cultures, options, parental_ratings};

pub(crate) fn routes(route: &mut Router) {
    route.get("/Localization/Cultures", api(cultures));
    route.get("/Localization/Countries", api(countries));
    route.get("/Localization/ParentalRatings", api(parental_ratings));
    route.get("/Localization/Options", api(options));
}
