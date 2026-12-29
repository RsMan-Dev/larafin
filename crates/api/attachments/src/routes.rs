use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{font, fonts, show};

/// The Jellyfin routes of the attachments and the fallback fonts, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Videos/{videoId}/{mediaSourceId}/Attachments/{index}", api(show));
        route.get("/FallbackFont/Fonts", api(fonts));
        route.get("/FallbackFont/Fonts/{name}", api(font));
    });
}
