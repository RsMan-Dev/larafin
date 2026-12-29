use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{episodes, next_up, seasons, upcoming};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Shows/NextUp", api(next_up));
        route.get("/Shows/Upcoming", api(upcoming));
        route.get("/Shows/{seriesId}/Seasons", api(seasons));
        route.get("/Shows/{seriesId}/Episodes", api(episodes));
    });
}
