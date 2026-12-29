use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::index;

/// The Jellyfin route of the media segments, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/MediaSegments/{itemId}", api(index));
    });
}
